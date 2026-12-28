//! The note editor: a GPUI element of our own over the note's document. It keeps the blocks it draws (a copy of the
//! document's list), asks the library to change the document, and lays out only the blocks that are on the screen.

mod draw;
mod files;
mod keys;
pub mod shape;
mod slash;

use crate::state::{self, Notes};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEvent, InputState};
use orbiterm_base::t;
use orbiterm_notes::document::{Block, Focus};
use orbiterm_notes::library::Library;
use orbiterm_notes::util::{byte_of, len16, slice16};
use orbiterm_notes::{editor as ops, markdown, secrets};
use serde_json::{json, Value};
use shape::Shaped;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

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
}

pub fn geom(b: &Block, u: f32, first: bool) -> Geom {
    let ind = b.indent as f32 * 20.0 * u;
    let mut g = Geom { top: 0.0, bottom: 0.0, pad_t: 0.0, pad_b: 0.0, x: ind, right: 0.0, font_px: FONT * u, line_h: FONT * 1.5 * u, bold: false, mono: false, fixed: None };
    match b.kind.as_str() {
        "h1" => {
            g.top = 10.0 * u;
            g.bottom = 2.0 * u;
            g.font_px = FONT * 1.875 * u;
            g.line_h = g.font_px * 1.3;
            g.bold = true;
            g.x = 0.0;
        }
        "h2" => {
            g.top = 8.0 * u;
            g.bottom = 1.0 * u;
            g.font_px = FONT * 1.5 * u;
            g.line_h = g.font_px * 1.3;
            g.bold = true;
            g.x = 0.0;
        }
        "h3" => {
            g.top = 6.0 * u;
            g.font_px = FONT * 1.25 * u;
            g.line_h = g.font_px * 1.3;
            g.bold = true;
            g.x = 0.0;
        }
        "todo" | "bullet" => g.x += (14.0 + 6.0) * u,
        "num" => g.x += (18.0 + 6.0) * u,
        "quote" => g.x = 13.0 * u,
        "code" => {
            g.top = 4.0 * u;
            g.bottom = 4.0 * u;
            g.pad_t = 8.0 * u;
            g.pad_b = 8.0 * u;
            g.x = 11.0 * u;
            g.right = 11.0 * u;
            g.font_px = FONT * 0.85 * u;
            g.line_h = g.font_px * 1.5;
            g.mono = true;
        }
        "divider" => g.fixed = Some(19.0 * u),
        "file" => g.fixed = Some(if file_is_picture(b) { 150.0 * u } else { 52.0 * u }),
        k if !orbiterm_notes::document::is_known(k) => g.fixed = Some(24.0 * u),
        _ => {}
    }
    if first {
        g.top = 0.0;
    }
    g
}

pub(crate) fn file_of(b: &Block) -> Option<&Value> {
    b.file()
}

fn file_is_picture(b: &Block) -> bool {
    file_of(b).is_some_and(|f| f.get("mime").and_then(Value::as_str).is_some_and(|m| m.starts_with("image/") && m != "image/svg+xml") && f.get("size").and_then(Value::as_u64).unwrap_or(0) <= 8 * 1024 * 1024)
}

/// Another writer in the note.
#[derive(Clone)]
pub struct Remote {
    pub id: u64,
    pub name: String,
    pub color: Hsla,
    pub caret: Option<(String, usize)>,
    pub anchor: Option<(String, usize)>,
}

pub enum EditorEvent {
    /// The text or the order of the blocks changed by this editor: the name follows the first line.
    Edited,
    /// The caret moved: a shared note tells the others.
    Caret,
    /// A file was asked for (the note's file picker).
    Say(String),
    /// Escape in the editor: the page gives the keyboard back.
    Leave,
}

#[derive(Default)]
pub(crate) struct Drag {
    pub text: bool,
    /// Blocks being moved by the grip: the ids, and the slot (the block they land after, None first).
    pub grip: Option<(Vec<String>, Option<usize>)>,
}

pub(crate) enum Bar {
    Find { input: Entity<InputState>, matches: Vec<(usize, usize, usize)>, at: usize },
    Link { input: Entity<InputState>, block: usize, from: usize, to: usize, bad: bool },
}

pub struct NoteEditor {
    pub(crate) lib: Arc<Library>,
    pub(crate) id: String,
    pub(crate) blocks: Vec<Block>,
    index: HashMap<String, usize>,
    pub(crate) cache: HashMap<String, Rc<Shaped>>,
    heights: HashMap<String, f32>,
    tops: Vec<f32>,
    tops_dirty: bool,
    pub caret: Pos,
    pub anchor: Option<Pos>,
    /// Whole blocks selected (first and last), as they light up.
    pub bsel: Option<(usize, usize)>,
    first_a: Option<usize>,
    pub(crate) focus: FocusHandle,
    pub(crate) scroll: f32,
    pub(crate) area: Bounds<Pixels>,
    pub(crate) width: f32,
    pub(crate) pad: (f32, f32, f32, f32),
    pub(crate) marked: Option<Range<usize>>,
    pub(crate) goal_x: Option<f32>,
    pub(crate) slash: Option<slash::Slash>,
    pub(crate) bar: Option<Bar>,
    pub(crate) drag: Drag,
    pub(crate) remote: Vec<Remote>,
    pub(crate) caret_rect: Option<Bounds<Pixels>>,
    pub(crate) caret_win: Option<Point<Pixels>>,
    pub(crate) vis: Vec<(usize, f32, Rc<Shaped>)>,
    pub(crate) hover: Option<usize>,
    pub(crate) hover_secret: Option<(usize, usize, usize)>,
    pub(crate) secret_cap: Option<Point<Pixels>>,
    pub(crate) drag_origin: Option<Pos>,
    pub(crate) copied_secret: Option<(usize, usize)>,
    pub(crate) menu: Option<(Entity<orbiterm_ui::menu::Menu>, Subscription)>,
    pub(crate) pictures: HashMap<String, Option<Arc<RenderImage>>>,
    pub(crate) family: SharedString,
    pub(crate) mono: SharedString,
    /// The note can't be written in now: it is in a window of its own, or a shared note has not arrived.
    pub read_only: bool,
    /// A shared note's text isn't here yet.
    pub waiting: bool,
    /// Whether the note shows its first-line hint (blank notes only).
    pub window: bool,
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
        self.lib.close_doc(&self.id);
    }
}

impl NoteEditor {
    pub fn new(id: &str, window_note: bool, cx: &mut Context<Self>) -> Self {
        let lib = state::library(cx).expect("the notes are open");
        let focus = cx.focus_handle();
        let mut me = NoteEditor {
            lib,
            id: id.to_owned(),
            blocks: Vec::new(),
            index: HashMap::new(),
            cache: HashMap::new(),
            heights: HashMap::new(),
            tops: vec![0.0],
            tops_dirty: false,
            caret: Pos::default(),
            anchor: None,
            bsel: None,
            first_a: None,
            focus,
            scroll: 0.0,
            area: Bounds::default(),
            width: 0.0,
            pad: if window_note { (12.0, 18.0, 32.0, 32.0) } else { (8.0, 12.0, 28.0, 28.0) },
            marked: None,
            goal_x: None,
            slash: None,
            bar: None,
            drag: Drag::default(),
            remote: Vec::new(),
            caret_rect: None,
            caret_win: None,
            vis: Vec::new(),
            hover: None,
            hover_secret: None,
            secret_cap: None,
            drag_origin: None,
            copied_secret: None,
            menu: None,
            pictures: HashMap::new(),
            family: ".SystemUIFont".into(),
            mono: orbiterm_ui::mono(),
            read_only: false,
            waiting: false,
            window: window_note,
            typed_at: None,
            _subs: Vec::new(),
        };
        me.reload();
        // The note changed under us (an AI, another window, the line): drawn again.
        if let Some(notes) = state::global(cx) {
            let sub = cx.subscribe(&notes, |this, _, ev: &state::NotesEvent, cx| {
                if let state::NotesEvent::Changed(id) = ev
                    && *id == this.id {
                        this.changed_outside(cx);
                    }
            });
            me._subs.push(sub);
        }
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

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
    }

    /// Reads the blocks again from the document.
    pub fn reload(&mut self) {
        let list = self.lib.with_doc(&self.id, |d| (d.list(), d.waiting())).unwrap_or_default();
        self.blocks = list.0;
        self.waiting = list.1;
        if self.blocks.is_empty() {
            self.blocks.push(Block::new("p", ""));
        }
        self.index = self.blocks.iter().enumerate().map(|(i, b)| (b.id.clone(), i)).collect();
        let live: std::collections::HashSet<&String> = self.index.keys().collect();
        self.cache.retain(|k, _| live.contains(k));
        self.heights.retain(|k, _| live.contains(k));
        self.tops_dirty = true;
        let last = self.blocks.len() - 1;
        self.caret.b = self.caret.b.min(last);
        self.caret.at = self.caret.at.min(len16(&self.blocks[self.caret.b].text));
        if let Some(a) = self.anchor.as_mut() {
            a.b = a.b.min(last);
            a.at = a.at.min(len16(&self.blocks[a.b].text));
        }
        if let Some((a, z)) = self.bsel {
            self.bsel = Some((a.min(last), z.min(last)));
        }
    }

    fn changed_outside(&mut self, cx: &mut Context<Self>) {
        let was = self.blocks.get(self.caret.b).map(|b| b.id.clone());
        self.reload();
        if let Some(i) = was.and_then(|id| self.index.get(&id).copied()) {
            self.caret.b = i;
            self.caret.at = self.caret.at.min(len16(&self.blocks[i].text));
        }
        cx.notify();
    }

    // ---------- where things are ----------

    pub(crate) fn unit(window: &Window) -> f32 {
        f32::from(window.rem_size()) / 12.5
    }

    fn estimate(&self, i: usize, u: f32) -> f32 {
        let b = &self.blocks[i];
        let g = geom(b, u, i == 0);
        if let Some(h) = g.fixed {
            return g.top + h + g.bottom;
        }
        let avail = (self.width - g.x - g.right).max(40.0);
        let per = (g.font_px * 0.52).max(1.0);
        let mut rows = 0.0;
        for l in b.text.split('\n') {
            rows += ((l.chars().count() as f32 * per) / avail).ceil().max(1.0);
        }
        g.top + g.pad_t + rows * g.line_h + g.pad_b + g.bottom
    }

    pub(crate) fn height_of(&self, i: usize, u: f32) -> f32 {
        self.heights.get(&self.blocks[i].id).copied().unwrap_or_else(|| self.estimate(i, u))
    }

    pub(crate) fn rebuild_tops(&mut self, u: f32) {
        let mut tops = Vec::with_capacity(self.blocks.len() + 1);
        let mut y = 0.0;
        for i in 0..self.blocks.len() {
            tops.push(y);
            y += self.height_of(i, u);
        }
        tops.push(y);
        self.tops = tops;
        self.tops_dirty = false;
    }

    pub(crate) fn total(&self) -> f32 {
        *self.tops.last().unwrap_or(&0.0)
    }

    pub(crate) fn block_at_y(&self, y: f32) -> usize {
        self.tops.partition_point(|t| *t <= y).saturating_sub(1).min(self.blocks.len().saturating_sub(1))
    }

    /// The text of a block as drawn, shaped now when it isn't yet.
    pub(crate) fn shaped(&mut self, i: usize, window: &mut Window) -> Rc<Shaped> {
        let u = Self::unit(window);
        let b = &self.blocks[i];
        let g = geom(b, u, i == 0);
        let caret_here = (self.caret.b == i && self.anchor.is_none_or(|a| a == self.caret)).then_some(self.caret.at);
        let mut found: Vec<(usize, usize)> = Vec::new();
        let mut found_now = None;
        if let Some(Bar::Find { matches, at, .. }) = &self.bar {
            for (n, (bi, s, e)) in matches.iter().enumerate() {
                if *bi == i {
                    if n == *at {
                        found_now = Some(found.len());
                    }
                    found.push((*s, *e));
                }
            }
        }
        let look = shape::Look {
            width: (self.width - g.x - g.right).max(20.0),
            font_px: g.font_px,
            line_h: g.line_h,
            color: self.color_of(b),
            bold: g.bold,
            mono: g.mono,
            caret: caret_here,
            found: &found,
            found_now,
        };
        let key = shape::key_of(b, &look, &g);
        if let Some(s) = self.cache.get(&b.id).filter(|s| s.key == key) {
            return s.clone();
        }
        let family = if g.mono { self.mono.clone() } else { self.family.clone() };
        let s = Rc::new(Shaped::build(window, b, &look, &g, key, &family));
        let h = g.top + g.pad_t + s.height + g.pad_b + g.bottom;
        let id = b.id.clone();
        if self.heights.get(&id).is_none_or(|old| (old - h).abs() > 0.01) {
            self.heights.insert(id.clone(), h);
            self.tops_dirty = true;
        }
        self.cache.insert(id, s.clone());
        s
    }

    pub(crate) fn color_of(&self, b: &Block) -> Hsla {
        match b.kind.as_str() {
            "h1" | "h2" | "h3" | "quote" => crate::c("hi"),
            "todo" if b.checked => crate::c("dim"),
            "code" => crate::c("code-fg"),
            _ => crate::c("txt"),
        }
    }

    /// The caret's place from the top of the content: x from the text's left edge of the page, y from the note's top.
    pub(crate) fn place_of(&mut self, p: Pos, window: &mut Window) -> (f32, f32, f32) {
        let u = Self::unit(window);
        if self.tops_dirty {
            self.rebuild_tops(u);
        }
        let s = self.shaped(p.b, window);
        if self.tops_dirty {
            self.rebuild_tops(u);
        }
        let b = &self.blocks[p.b];
        let g = geom(b, u, p.b == 0);
        let (x, y) = s.point_for(&b.text, p.at);
        (g.x + x, self.tops[p.b] + g.top + g.pad_t + y, s.line_h)
    }

    /// Scrolls so the caret is in view.
    pub(crate) fn reveal(&mut self, window: &mut Window) {
        let (_, y, lh) = self.place_of(self.caret, window);
        let h = f32::from(self.area.size.height) - self.pad.0 - self.pad.2;
        if h <= 0.0 {
            return;
        }
        if y < self.scroll {
            self.scroll = y - lh;
        } else if y + lh * 2.0 > self.scroll + h {
            self.scroll = y + lh * 2.0 - h;
        }
        self.scroll = self.scroll.clamp(0.0, (self.total() - h * 0.5).max(0.0));
    }

    // ---------- the selection ----------

    pub fn selection(&self) -> Option<(Pos, Pos)> {
        let a = self.anchor?;
        if a == self.caret {
            return None;
        }
        Some(if a < self.caret { (a, self.caret) } else { (self.caret, a) })
    }

    pub fn selected_text(&self) -> String {
        if let Some((a, z)) = self.bsel {
            let end = z.min(self.blocks.len().saturating_sub(1));
            return markdown::to_text(&self.blocks[..=end], a);
        }
        let Some((a, z)) = self.selection() else { return String::new() };
        let mut out = String::new();
        for i in a.b..=z.b {
            let b = &self.blocks[i];
            if !b.has_text() {
                continue;
            }
            let s = if i == a.b { a.at } else { 0 };
            let e = if i == z.b { z.at } else { len16(&b.text) };
            if !out.is_empty() || i > a.b {
                out.push('\n');
            }
            out.push_str(slice16(&b.text, s, e));
        }
        out
    }

    fn clear_selection(&mut self) {
        self.anchor = None;
        self.bsel = None;
    }

    pub(crate) fn set_caret(&mut self, p: Pos, extend: bool) {
        if extend {
            if self.anchor.is_none() {
                self.anchor = Some(self.caret);
            }
        } else {
            self.anchor = None;
        }
        self.bsel = None;
        self.caret = p;
        self.first_a = None;
    }

    fn here(&self) -> Option<Focus> {
        Some(Focus { id: self.blocks.get(self.caret.b)?.id.clone(), at: self.caret.at })
    }

    pub(crate) fn go(&mut self, f: Option<Focus>, cx: &mut Context<Self>) {
        let Some(f) = f else { return };
        if let Some(i) = self.index.get(&f.id).copied() {
            self.caret = Pos { b: i, at: f.at.min(len16(&self.blocks[i].text)) };
            self.anchor = None;
            self.bsel = None;
        }
        cx.emit(EditorEvent::Caret);
    }

    // ---------- changing the document ----------

    pub(crate) fn edit<R>(&mut self, f: impl FnOnce(&mut orbiterm_notes::document::NoteDoc) -> R) -> Option<R> {
        if self.read_only || self.waiting {
            return None;
        }
        let at = self.here();
        self.lib.with_doc(&self.id, |d| {
            d.remember_focus(at);
            f(d)
        })
    }

    /// An operation that moves blocks about: the blocks are read again, the cursor goes where it says.
    pub(crate) fn structural(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut orbiterm_notes::document::NoteDoc) -> Option<Focus>) {
        let Some(focus) = self.edit(f) else { return };
        self.reload();
        self.go(focus, cx);
        self.after_edit(cx);
    }

    pub(crate) fn after_edit(&mut self, cx: &mut Context<Self>) {
        cx.emit(EditorEvent::Edited);
        cx.notify();
    }

    fn delete_range(&mut self, a: Pos, z: Pos) {
        if a == z {
            return;
        }
        let (ida, idz) = (self.blocks[a.b].id.clone(), self.blocks[z.b].id.clone());
        let la = len16(&self.blocks[a.b].text);
        let middle: Vec<String> = (a.b + 1..z.b).map(|i| self.blocks[i].id.clone()).collect();
        self.edit(|d| {
            if a.b == z.b {
                d.text_delete(&ida, a.at, z.at - a.at);
            } else {
                d.text_delete(&ida, a.at, la - a.at);
                d.text_delete(&idz, 0, z.at);
                d.remove(&middle);
                d.merge(&ida, &idz);
            }
        });
    }

    /// Typing: the selection is replaced by `s`.
    pub fn type_text(&mut self, s: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.insert_text(None, s, false, window, cx);
    }

    fn insert_text(&mut self, range: Option<Range<usize>>, s: &str, mark: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only || self.waiting || s.is_empty() && range.is_none() && self.selection().is_none() && !mark {
            return;
        }
        if self.bsel.is_some() {
            self.clear_blocks(cx);
        }
        if !self.blocks[self.caret.b].has_text() {
            return;
        }
        let multi = self.selection().is_some_and(|(a, z)| a.b != z.b);
        if range.is_none() && self.marked.is_none() && multi {
            let (a, z) = self.selection().unwrap_or_default();
            self.delete_range(a, z);
            self.reload();
            self.caret = a;
            self.anchor = None;
        }
        let b = self.caret.b;
        let (from, to) = match range.or_else(|| self.marked.clone()) {
            Some(r) => (r.start, r.end),
            None => match self.selection() {
                Some((a, z)) if a.b == z.b => (a.at, z.at),
                _ => (self.caret.at, self.caret.at),
            },
        };
        let n = len16(&self.blocks[b].text);
        let (from, to) = (from.min(n), to.min(n).max(from.min(n)));
        let id = self.blocks[b].id.clone();
        self.lib.typed();
        let text = s.to_owned();
        // A composition not finished is a step with the letters that follow it.
        self.edit(|d| {
            d.text_replace(&id, from, to, &text);
        });
        self.splice(b, from, to, s);
        let end = from + len16(s);
        self.caret = Pos { b, at: end };
        self.anchor = None;
        self.marked = mark.then_some(from..end);
        self.goal_x = None;
        self.first_a = None;
        self.typed_at = Some(std::time::Instant::now());
        // Markdown's markers at a plain block's start, and the "/" menu.
        if !mark && self.blocks[b].kind == "p" && matches!(s, " " | "`" | "-") && ops_marker_possible(&self.blocks[b].text) {
            let at = self.caret.at;
            let id = self.blocks[b].id.clone();
            let f = self.edit(|d| ops::marker(d, &id, at));
            if let Some(Some(f)) = f {
                self.reload();
                self.go(Some(f), cx);
            }
        }
        self.update_slash(cx);
        self.reveal(window);
        cx.emit(EditorEvent::Caret);
        self.after_edit(cx);
    }

    /// The same change in the copy of the block, and in its marks.
    fn splice(&mut self, b: usize, from: usize, to: usize, s: &str) {
        let blk = &mut self.blocks[b];
        let (bf, bt) = (byte_of(&blk.text, from), byte_of(&blk.text, to));
        blk.text.replace_range(bf..bt, s);
        let ins = len16(s) as isize;
        let del = (to - from) as isize;
        for runs in [&mut blk.hide, &mut blk.show] {
            let mut out = Vec::with_capacity(runs.len());
            for &(rs, re) in runs.iter() {
                let (mut ns, mut ne) = (rs as isize, re as isize);
                let (f, t) = (from as isize, to as isize);
                // What was cut away.
                for p in [&mut ns, &mut ne] {
                    if *p >= t {
                        *p -= del;
                    } else if *p > f {
                        *p = f;
                    }
                }
                // What was put in: a run that holds the place takes it in; one that begins or ends there doesn't.
                let inside = rs < from && re > to;
                if ins > 0 {
                    if inside {
                        ne += ins;
                    } else {
                        if ns >= f && !(rs == from && rs < to) || ns > f {
                            ns += ins;
                        }
                        if ne > f || (ne == f && false) {
                            ne += ins;
                        }
                    }
                }
                if ne > ns {
                    out.push((ns as usize, ne as usize));
                }
            }
            *runs = out;
        }
        self.cache.remove(&self.blocks[b].id);
        self.heights.remove(&self.blocks[b].id);
        self.tops_dirty = true;
    }

    fn clear_blocks(&mut self, cx: &mut Context<Self>) {
        let Some((a, z)) = self.bsel.take() else { return };
        let ids: Vec<String> = self.blocks[a..=z.min(self.blocks.len() - 1)].iter().map(|b| b.id.clone()).collect();
        let before = a.checked_sub(1).map(|i| self.blocks[i].id.clone());
        let all = ids.len() == self.blocks.len();
        self.edit(|d| {
            d.remove(&ids);
            if all {
                d.insert(None, &[Block::new("p", "")]);
            }
        });
        self.reload();
        let at = before.and_then(|id| self.index.get(&id).copied()).map_or(0, |i| i + 1).min(self.blocks.len() - 1);
        self.caret = Pos { b: at, at: 0 };
        self.anchor = None;
        self.after_edit(cx);
    }

    pub fn enter(&mut self, soft: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.bsel.is_some() {
            self.clear_blocks(cx);
            return;
        }
        let b = &self.blocks[self.caret.b];
        if !b.has_text() {
            return;
        }
        if soft || b.kind == "code" {
            self.insert_text(None, "\n", false, window, cx);
            return;
        }
        let (id, a, z) = match self.selection() {
            Some((a, z)) if a.b == z.b => (b.id.clone(), a.at, z.at),
            Some((a, z)) => {
                self.delete_range(a, z);
                self.reload();
                self.caret = a;
                self.anchor = None;
                (self.blocks[a.b].id.clone(), a.at, a.at)
            }
            None => (b.id.clone(), self.caret.at, self.caret.at),
        };
        self.structural(cx, |d| ops::enter(d, &id, a, z));
        self.close_slash();
        self.reveal(window);
    }

    pub fn backspace(&mut self, word: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.bsel.is_some() {
            return self.clear_blocks(cx);
        }
        if let Some((a, z)) = self.selection() {
            if a.b == z.b {
                self.insert_text(None, "", false, window, cx);
            } else {
                self.delete_range(a, z);
                self.reload();
                self.caret = a;
                self.anchor = None;
                self.after_edit(cx);
            }
            return;
        }
        let b = &self.blocks[self.caret.b];
        if self.caret.at == 0 {
            let id = b.id.clone();
            self.structural(cx, |d| ops::backspace(d, &id));
        } else if b.has_text() {
            let to = self.caret.at;
            let from = if word { self.word_start(self.caret) } else { prev_char(&b.text, to) };
            self.insert_text(Some(from..to), "", false, window, cx);
        }
        self.update_slash(cx);
        self.reveal(window);
    }

    pub fn delete_forward(&mut self, word: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.bsel.is_some() {
            return self.clear_blocks(cx);
        }
        if let Some((a, z)) = self.selection() {
            if a.b == z.b {
                self.insert_text(None, "", false, window, cx);
            } else {
                self.delete_range(a, z);
                self.reload();
                self.caret = a;
                self.anchor = None;
                self.after_edit(cx);
            }
            return;
        }
        let b = &self.blocks[self.caret.b];
        let n = len16(&b.text);
        if self.caret.at >= n {
            let id = b.id.clone();
            self.structural(cx, |d| ops::delete_forward(d, &id));
        } else {
            let from = self.caret.at;
            let to = if word { self.word_end(self.caret) } else { next_char(&b.text, from) };
            self.insert_text(Some(from..to), "", false, window, cx);
        }
    }

    pub fn indent(&mut self, by: i32, window: &mut Window, cx: &mut Context<Self>) {
        let b = &self.blocks[self.caret.b];
        if b.kind == "code" {
            if by > 0 {
                self.insert_text(None, "  ", false, window, cx);
            }
            return;
        }
        let (id, at) = (b.id.clone(), self.caret.at);
        self.structural(cx, |d| ops::indent_by(d, &id, by, at));
    }

    pub fn undo(&mut self, redo: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only || self.waiting {
            return;
        }
        let f = if redo { self.lib.redo(&self.id) } else { self.lib.undo(&self.id) };
        self.reload();
        self.close_slash();
        if let Some(f) = f {
            self.go(f, cx);
        }
        self.after_edit(cx);
        self.reveal(window);
    }

    /// The block made another kind (the "/" menu, a marker).
    pub(crate) fn retype(&mut self, kind: &str, cx: &mut Context<Self>) {
        let (id, at) = (self.blocks[self.caret.b].id.clone(), self.caret.at);
        let kind = kind.to_owned();
        self.structural(cx, |d| ops::retype(d, &id, &kind, at));
    }

    pub fn toggle_todo(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(b) = self.blocks.get(i) else { return };
        let (id, on) = (b.id.clone(), !b.checked);
        self.edit(|d| {
            d.stop_capturing();
            d.set_checked(&id, on);
        });
        self.blocks[i].checked = on;
        self.cache.remove(&id);
        self.after_edit(cx);
    }

    pub fn remove_block(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(b) = self.blocks.get(i) else { return };
        let id = b.id.clone();
        self.edit(|d| {
            d.stop_capturing();
            d.remove(std::slice::from_ref(&id));
            if d.is_empty() {
                d.insert(None, &[Block::new("p", "")]);
            }
        });
        self.reload();
        self.after_edit(cx);
    }

    /// Blocks moved one place up or down (⌥⇧↑ ↓).
    pub(crate) fn move_by(&mut self, dir: i32, cx: &mut Context<Self>) {
        let (a, z) = self.bsel.unwrap_or((self.caret.b, self.caret.b));
        let ids: Vec<String> = self.blocks[a..=z].iter().map(|b| b.id.clone()).collect();
        let after = if dir < 0 {
            if a < 2 { None } else { Some(self.blocks[a - 2].id.clone()) }
        } else {
            match self.blocks.get(z + 1) {
                Some(n) => Some(n.id.clone()),
                None => return,
            }
        };
        if dir < 0 && a == 0 {
            return;
        }
        let focus = self.here();
        self.edit(|d| {
            d.stop_capturing();
            d.move_blocks(&ids, after.as_deref());
        });
        self.reload();
        if self.bsel.is_none() {
            self.go(focus, cx);
        } else if let Some(i) = self.index.get(&ids[0]).copied() {
            self.bsel = Some((i, i + ids.len() - 1));
        }
        self.after_edit(cx);
    }

    /// Hidden for everyone (⌘⇧H) or shown again: the selection, or the masked value the caret is in.
    pub fn toggle_hidden(&mut self, cx: &mut Context<Self>) {
        let mut spans: Vec<(usize, usize, usize)> = Vec::new();
        if let Some((a, z)) = self.bsel {
            for i in a..=z {
                if self.blocks[i].has_text() {
                    spans.push((i, 0, len16(&self.blocks[i].text)));
                }
            }
        } else if let Some((a, z)) = self.selection() {
            for i in a.b..=z.b {
                let b = &self.blocks[i];
                if !b.has_text() {
                    continue;
                }
                let (s, e) = (if i == a.b { a.at } else { 0 }, if i == z.b { z.at } else { len16(&b.text) });
                if e > s {
                    spans.push((i, s, e));
                }
            }
        } else if let Some(b) = self.blocks.get(self.caret.b)
            && let Some((s, e, _)) = secrets::run_at(&b.text, &b.hide, &b.show, self.caret.at) {
                spans.push((self.caret.b, s, e));
            }
        if spans.is_empty() {
            return;
        }
        let masked: Vec<(&str, &[(usize, usize)], &[(usize, usize)], usize, usize)> = spans.iter().map(|(i, s, e)| (self.blocks[*i].text.as_str(), self.blocks[*i].hide.as_slice(), self.blocks[*i].show.as_slice(), *s, *e)).collect();
        let hide = !secrets::all_masked(&masked);
        let todo: Vec<(String, String, usize, usize)> = spans.iter().map(|(i, s, e)| (self.blocks[*i].id.clone(), self.blocks[*i].text.clone(), *s, *e)).collect();
        self.edit(|d| {
            d.stop_capturing();
            for (id, text, s, e) in &todo {
                d.set_hidden(id, *s, *e, hide.then_some(true));
                if !hide {
                    for (ss, ee) in secrets::secrets_in(text) {
                        if ss < *e && ee > *s {
                            d.set_hidden(id, ss.max(*s), ee.min(*e), Some(false));
                        }
                    }
                }
            }
        });
        self.reload();
        self.after_edit(cx);
    }

    /// The whole value of the masked run the caret is in, for ⌘C with nothing selected: copied, never shown.
    pub(crate) fn secret_at_caret(&self) -> Option<String> {
        if self.selection().is_some() || self.bsel.is_some() {
            return None;
        }
        let b = self.blocks.get(self.caret.b)?;
        let m = secrets::masks(&b.text, &b.hide, &b.show);
        let k = m.iter().find(|x| self.caret.at > x.s && self.caret.at < x.e).or_else(|| m.iter().find(|x| self.caret.at >= x.s && self.caret.at <= x.e))?;
        Some(slice16(&b.text, k.s, k.e).to_owned())
    }

    // ---------- the clipboard ----------

    pub fn copy(&mut self, cut: bool, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.selected_text();
        if text.is_empty() {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        if cut && !self.read_only {
            if self.bsel.is_some() {
                self.clear_blocks(cx);
            } else {
                self.backspace(false, window, cx);
            }
        }
    }

    pub fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only || self.waiting {
            return;
        }
        let Some(item) = cx.read_from_clipboard() else { return };
        if self.paste_files(&item, window, cx) {
            return;
        }
        let Some(text) = item.text() else { return };
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        if text.is_empty() {
            return;
        }
        if let Some((a, z)) = self.bsel.take() {
            // Pasted over selected blocks, the lines take their place.
            let ids: Vec<String> = self.blocks[a..=z].iter().map(|b| b.id.clone()).collect();
            let before = a.checked_sub(1).map(|i| self.blocks[i].id.clone());
            let made = markdown::from_text(&text);
            let last = made.last().map(|b| b.id.clone());
            self.edit(|d| {
                d.stop_capturing();
                d.remove(&ids);
                d.insert(before.as_deref(), &made);
            });
            self.reload();
            if let Some(i) = last.and_then(|id| self.index.get(&id).copied()) {
                self.caret = Pos { b: i, at: len16(&self.blocks[i].text) };
            }
            self.after_edit(cx);
            return;
        }
        if let Some((a, z)) = self.selection()
            && a.b != z.b {
                self.delete_range(a, z);
                self.reload();
                self.caret = a;
                self.anchor = None;
            }
        let b = &self.blocks[self.caret.b];
        if !b.has_text() {
            return;
        }
        let (id, s, e) = match self.selection() {
            Some((a, z)) => (b.id.clone(), a.at, z.at),
            None => (b.id.clone(), self.caret.at, self.caret.at),
        };
        self.lib.typed();
        self.structural(cx, |d| ops::paste(d, &id, s, e, &text));
        self.anchor = None;
        self.reveal(window);
    }

    // ---------- moving the caret ----------

    fn textual(&self, from: usize, dir: isize) -> Option<usize> {
        let mut i = from as isize + dir;
        while i >= 0 && (i as usize) < self.blocks.len() {
            if self.blocks[i as usize].has_text() {
                return Some(i as usize);
            }
            i += dir;
        }
        None
    }

    pub(crate) fn word_start(&self, p: Pos) -> usize {
        let t = &self.blocks[p.b].text;
        let mut i = byte_of(t, p.at);
        let chars: Vec<(usize, char)> = t[..i].char_indices().collect();
        let mut k = chars.len();
        while k > 0 && !chars[k - 1].1.is_alphanumeric() {
            k -= 1;
        }
        while k > 0 && chars[k - 1].1.is_alphanumeric() {
            k -= 1;
        }
        if k < chars.len() {
            i = chars[k].0;
        } else {
            i = 0;
        }
        if chars.is_empty() { 0 } else { orbiterm_notes::util::u16_of(t, i) }
    }

    pub(crate) fn word_end(&self, p: Pos) -> usize {
        let t = &self.blocks[p.b].text;
        let from = byte_of(t, p.at);
        let mut it = t[from..].char_indices().peekable();
        let mut end = 0;
        while let Some(&(i, c)) = it.peek() {
            if c.is_alphanumeric() {
                break;
            }
            end = i + c.len_utf8();
            it.next();
        }
        while let Some(&(i, c)) = it.peek() {
            if !c.is_alphanumeric() {
                break;
            }
            end = i + c.len_utf8();
            it.next();
        }
        orbiterm_notes::util::u16_of(t, from + end)
    }

    pub fn move_horizontal(&mut self, dir: isize, word: bool, line: bool, extend: bool, window: &mut Window, cx: &mut Context<Self>) {
        let b = self.caret.b;
        if self.bsel.is_some() && !extend {
            let (a, z) = self.bsel.unwrap_or_default();
            let (i, at) = if dir < 0 { (a, 0) } else { (z, len16(&self.blocks[z].text)) };
            let i = if self.blocks[i].has_text() { i } else { self.textual(i, dir).unwrap_or(i) };
            self.set_caret(Pos { b: i, at: at.min(len16(&self.blocks[i].text)) }, false);
            return self.finish_move(window, cx);
        }
        if !extend && let Some((a, z)) = self.selection() {
            if !word && !line {
                self.set_caret(if dir < 0 { a } else { z }, false);
                return self.finish_move(window, cx);
            }
        }
        let text = &self.blocks[b].text;
        let n = len16(text);
        let to = if line {
            if dir < 0 { Some(self.row_edge(b, true, window)) } else { Some(self.row_edge(b, false, window)) }
        } else if dir < 0 {
            if self.caret.at == 0 {
                None
            } else if word {
                Some(self.word_start(self.caret))
            } else {
                Some(prev_char(text, self.caret.at))
            }
        } else if self.caret.at >= n {
            None
        } else if word {
            Some(self.word_end(self.caret))
        } else {
            Some(next_char(text, self.caret.at))
        };
        let next = match to {
            Some(at) => Pos { b, at },
            None => match self.textual(b, dir) {
                Some(i) => Pos { b: i, at: if dir < 0 { len16(&self.blocks[i].text) } else { 0 } },
                None => return,
            },
        };
        self.set_caret(next, extend);
        self.goal_x = None;
        self.finish_move(window, cx);
    }

    fn row_edge(&mut self, b: usize, start: bool, window: &mut Window) -> usize {
        let s = self.shaped(b, window);
        let real = &self.blocks[b].text;
        let shown = s.map.to_shown(real, byte_of(real, self.caret.at));
        let rows = s.rows();
        let row = rows.iter().find(|(_, rs, re)| shown >= *rs && shown <= *re).copied().unwrap_or((0.0, 0, s.shown.len()));
        let target = if start { row.1 } else { row.2 };
        orbiterm_notes::util::u16_of(real, s.map.to_real(real, target))
    }

    pub fn move_vertical(&mut self, dir: isize, page: bool, extend: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.bsel.is_some() && !extend {
            return self.move_horizontal(dir, false, false, false, window, cx);
        }
        let u = Self::unit(window);
        let (x, y, lh) = self.place_of(self.caret, window);
        let x = *self.goal_x.get_or_insert(x);
        let step = if page { (f32::from(self.area.size.height) - 40.0 * u).max(lh) } else { lh };
        let ty = y + dir as f32 * step + lh * 0.5;
        if ty < 0.0 {
            let p = Pos { b: self.textual(0, 1).unwrap_or(0).min(if self.blocks[0].has_text() { 0 } else { usize::MAX }), at: 0 };
            let p = if self.blocks[0].has_text() { Pos { b: 0, at: 0 } } else { p };
            self.set_caret(p, extend);
            return self.finish_move(window, cx);
        }
        if ty > self.total() {
            let last = self.textual(self.blocks.len(), -1).unwrap_or(0);
            self.set_caret(Pos { b: last, at: len16(&self.blocks[last].text) }, extend);
            return self.finish_move(window, cx);
        }
        let mut p = self.pos_at(x, ty, window);
        // A divider or a file is passed over.
        if !self.blocks[p.b].has_text() {
            let from = p.b;
            let Some(i) = self.textual(from, dir).or_else(|| self.textual(from, -dir)) else { return };
            p = Pos { b: i, at: if dir < 0 { len16(&self.blocks[i].text) } else { 0 } };
        }
        self.set_caret(p, extend);
        self.finish_move(window, cx);
    }

    /// The place at x (from the page's left) and y (from the note's top).
    pub(crate) fn pos_at(&mut self, x: f32, y: f32, window: &mut Window) -> Pos {
        let u = Self::unit(window);
        if self.tops_dirty {
            self.rebuild_tops(u);
        }
        let i = self.block_at_y(y);
        let b = &self.blocks[i];
        if !b.has_text() {
            return Pos { b: i, at: 0 };
        }
        let g = geom(b, u, i == 0);
        let s = self.shaped(i, window);
        let at = s.index_at(&self.blocks[i].text, x - g.x, y - self.tops[i] - g.top - g.pad_t);
        Pos { b: i, at }
    }

    pub(crate) fn finish_move(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_slash();
        self.reveal(window);
        cx.emit(EditorEvent::Caret);
        cx.notify();
    }

    pub fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let b = self.caret.b;
        let whole = self.selection().is_some_and(|(a, z)| a.b == b && z.b == b && a.at == 0 && z.at == len16(&self.blocks[b].text));
        if self.first_a == Some(b) || whole {
            self.bsel = Some((0, self.blocks.len() - 1));
            self.anchor = None;
            self.first_a = None;
        } else {
            self.first_a = Some(b);
            self.anchor = Some(Pos { b, at: 0 });
            self.caret.at = len16(&self.blocks[b].text);
            self.bsel = None;
        }
        self.finish_move(window, cx);
    }

    /// Esc: lets go of a selection of blocks, else gives the keyboard back.
    pub fn escape(&mut self, cx: &mut Context<Self>) {
        if self.slash.is_some() {
            self.close_slash();
        } else if self.bar.is_some() {
            self.bar = None;
        } else if self.bsel.is_some() || self.anchor.is_some() {
            self.clear_selection();
        } else {
            cx.emit(EditorEvent::Leave);
        }
        cx.notify();
    }

    // ---------- the find bar and the link bar ----------

    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t("common.search")));
        let sub = cx.subscribe_in(&input, window, |this, input, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change => {
                let q = input.read(cx).value().to_string();
                this.find_all(&q, window);
                cx.notify();
            }
            InputEvent::PressEnter { shift, .. } => {
                this.find_step(if *shift { -1 } else { 1 }, window, cx);
            }
            _ => {}
        });
        self._subs.push(sub);
        input.update(cx, |i, cx| i.focus(window, cx));
        self.bar = Some(Bar::Find { input, matches: Vec::new(), at: 0 });
        cx.notify();
    }

    fn find_all(&mut self, q: &str, window: &mut Window) {
        let q = q.to_lowercase();
        let mut found = Vec::new();
        if !q.is_empty() {
            let ql = len16(&q);
            for (i, b) in self.blocks.iter().enumerate() {
                if !b.has_text() {
                    continue;
                }
                let low = b.text.to_lowercase();
                // Lower-casing can change a letter's length: only blocks where it didn't are searched by place.
                if len16(&low) != len16(&b.text) {
                    continue;
                }
                let mut from = 0;
                while let Some(p) = low[from..].find(&q) {
                    let s = orbiterm_notes::util::u16_of(&low, from + p);
                    found.push((i, s, s + ql));
                    from += p + q.len().max(1);
                }
            }
        }
        if let Some(Bar::Find { matches, at, .. }) = self.bar.as_mut() {
            *matches = found;
            *at = 0;
        }
        self.cache.clear();
        self.find_show(window);
    }

    fn find_show(&mut self, window: &mut Window) {
        let Some(Bar::Find { matches, at, .. }) = &self.bar else { return };
        if let Some(&(b, s, e)) = matches.get(*at) {
            self.anchor = Some(Pos { b, at: s });
            self.caret = Pos { b, at: e };
            self.reveal(window);
        }
    }

    pub fn find_step(&mut self, dir: isize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Bar::Find { matches, at, .. }) = self.bar.as_mut()
            && !matches.is_empty() {
                *at = (*at as isize + dir).rem_euclid(matches.len() as isize) as usize;
            }
        self.cache.clear();
        self.find_show(window);
        cx.notify();
    }

    pub fn open_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((a, z)) = self.selection().filter(|(a, z)| a.b == z.b) else { return };
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t("notes.link.ph")));
        let sub = cx.subscribe_in(&input, window, |this, input, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                let raw = input.read(cx).value().to_string();
                this.set_link(&raw, window, cx);
            }
        });
        self._subs.push(sub);
        input.update(cx, |i, cx| i.focus(window, cx));
        self.bar = Some(Bar::Link { input, block: a.b, from: a.at, to: z.at, bad: false });
        cx.notify();
    }

    fn set_link(&mut self, raw: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Bar::Link { block, from, to, .. }) = &self.bar else { return };
        let (b, from, to) = (*block, *from, *to);
        let words = slice16(&self.blocks[b].text, from, to).to_owned();
        let id = self.blocks[b].id.clone();
        if raw.trim().is_empty() {
            // Unlink: the Markdown around the words goes.
            self.bar = None;
            cx.notify();
            return;
        }
        let Some(address) = markdown::address_of(raw) else {
            if let Some(Bar::Link { bad, .. }) = self.bar.as_mut() {
                *bad = true;
            }
            cx.notify();
            return;
        };
        self.bar = None;
        let md = format!("[{}]({address})", words.replace(['[', ']'], ""));
        self.lib.typed();
        self.edit(|d| {
            d.stop_capturing();
            d.text_replace(&id, from, to, &md);
        });
        self.reload();
        self.caret = Pos { b, at: from + len16(&md) };
        self.anchor = None;
        self.after_edit(cx);
        self.focus(window, cx);
    }

    // ---------- the others ----------

    /// The carets of the others in a shared note (from the live line's states, `{ u, c: { b, a, h } }`).
    pub fn set_others(&mut self, others: &[(u64, String)], cx: &mut Context<Self>) {
        let mut out = Vec::new();
        for (id, json) in others {
            let Ok(v) = serde_json::from_str::<Value>(json) else { continue };
            let user = v.get("u");
            let name = user.and_then(|u| u.get("name")).and_then(Value::as_str).unwrap_or("?").to_owned();
            let color = user.and_then(|u| u.get("color")).and_then(Value::as_str).and_then(|c| Rgba::try_from(c).ok()).map_or_else(|| crate::c("accent"), Into::into);
            let c = v.get("c").filter(|c| c.is_object());
            let (caret, anchor) = match c {
                Some(c) => {
                    let pos = |k: &str| c.get(k).and_then(|r| self.lib.with_doc(&self.id, |d| d.abs_pos(r)).flatten());
                    (pos("h").or_else(|| pos("a")), pos("a"))
                }
                None => (None, None),
            };
            out.push(Remote { id: *id, name, color, caret, anchor });
        }
        self.set_remote(out, cx);
    }

    pub fn set_remote(&mut self, list: Vec<Remote>, cx: &mut Context<Self>) {
        self.remote = list;
        cx.notify();
    }

    /// My own caret as the line wants it: `{ b, a, h }`.
    pub fn cursor_state(&self) -> Option<Value> {
        let b = self.blocks.get(self.caret.b)?;
        if !b.has_text() {
            return None;
        }
        let head = self.lib.with_doc(&self.id, |d| d.rel_pos(&b.id, self.caret.at, false)).flatten()?;
        let anchor = match self.anchor.and_then(|a| self.blocks.get(a.b).map(|x| (x.id.clone(), a.at))) {
            Some((id, at)) => self.lib.with_doc(&self.id, |d| d.rel_pos(&id, at, false)).flatten().unwrap_or_else(|| head.clone()),
            None => head.clone(),
        };
        Some(json!({ "b": b.id, "a": anchor, "h": head }))
    }

    /// Takes the caret to where somebody else's is.
    pub fn jump_to(&mut self, block_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self.index.get(block_id).copied() {
            self.caret = Pos { b: i, at: 0 };
            self.anchor = None;
            self.reveal(window);
            cx.notify();
        }
    }

    pub fn first_line_hint(&self) -> bool {
        self.blocks.len() == 1 && self.blocks[0].kind == "p" && self.blocks[0].text.is_empty()
    }

    /// Whether anything is on the page.
    pub fn is_blank(&self) -> bool {
        self.first_line_hint()
    }
}

fn ops_marker_possible(text: &str) -> bool {
    text.len() <= 8
}

pub(crate) fn prev_char(text: &str, at: usize) -> usize {
    let b = byte_of(text, at);
    text[..b].chars().next_back().map_or(0, |c| at.saturating_sub(c.len_utf16()))
}

pub(crate) fn next_char(text: &str, at: usize) -> usize {
    let b = byte_of(text, at);
    text[b..].chars().next().map_or(at, |c| at + c.len_utf16())
}

impl Render for NoteEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        let canvas = self.canvas(view, cx);
        let focused = self.focus.is_focused(window);
        let bar = self.render_bar(cx);
        let slash = self.render_slash(cx);
        let cap = self.render_capsule(cx);
        div()
            .id("note-editor")
            .key_context("NoteEditor")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| this.key_down(ev, window, cx)))
            .relative()
            .size_full()
            .overflow_hidden()
            .font_family(self.family.clone())
            .text_size(orbiterm_ui::em(1.04))
            .when(focused, |d| d.cursor_text())
            .child(canvas)
            .children(bar)
            .children(slash)
            .children(cap)
    }
}

impl NoteEditor {
    fn render_bar(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let bar = self.bar.as_ref()?;
        let (input, extra): (Entity<InputState>, Option<String>) = match bar {
            Bar::Find { input, matches, at } => (input.clone(), Some(if matches.is_empty() { t("notes.menu.none") } else { format!("{} / {}", at + 1, matches.len()) })),
            Bar::Link { input, bad, .. } => (input.clone(), bad.then(|| t("notes.link.aria"))),
        };
        let link = matches!(bar, Bar::Link { .. });
        let this = cx.weak_entity();
        Some(
            div()
                .absolute()
                .top(px(6.0))
                .right(px(14.0))
                .flex()
                .items_center()
                .gap(orbiterm_ui::em(0.6))
                .p(orbiterm_ui::em(0.4))
                .rounded(orbiterm_ui::em(0.5))
                .border_1()
                .border_color(orbiterm_ui::line())
                .bg(crate::c("panel"))
                .shadow_lg()
                .child(div().w(orbiterm_ui::em(18.0)).child(orbiterm_ui::field(Input::new(&input))))
                .when_some(extra, |d, x| d.child(div().text_color(if link { crate::c("red") } else { crate::c("txt3") }).child(x)))
                .child(
                    orbiterm_ui::icon_button("bar-close", orbiterm_ui::icons::CLOSE, t("common.close"))
                        .on_click(move |_, window, cx| {
                            let _ = this.update(cx, |ed, cx| {
                                ed.bar = None;
                                ed.focus(window, cx);
                                cx.notify();
                            });
                        }),
                )
                .into_any_element(),
        )
    }
}


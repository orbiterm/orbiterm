//! Taking the caret about.

use super::{geom, NoteEditor, Pos};
use crate::editor::EditorEvent;
use gpui::*;
use orbiterm_notes::util::{byte_of, len16, u16_of};
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

/// The place before `at` a caret can be in: an emoji or a letter with its accents is one step.
pub(crate) fn prev(text: &str, at: usize) -> usize {
    let b = byte_of(text, at);
    match GraphemeCursor::new(b, text.len(), true).prev_boundary(text, 0) {
        Ok(Some(p)) => at - len16(&text[p..b]),
        _ => 0,
    }
}

pub(crate) fn next(text: &str, at: usize) -> usize {
    let b = byte_of(text, at);
    match GraphemeCursor::new(b, text.len(), true).next_boundary(text, 0) {
        Ok(Some(n)) => at + len16(&text[b..n]),
        _ => len16(text),
    }
}

impl NoteEditor {
    /// The nearest block with text before (-1) or after (1) block `from`.
    pub(crate) fn textual(&self, from: usize, dir: isize) -> Option<usize> {
        if dir < 0 { (0..from).rev().find(|i| self.blocks[*i].has_text()) } else { (from + 1..self.blocks.len()).find(|i| self.blocks[*i].has_text()) }
    }

    pub(crate) fn word_start(&self, p: Pos) -> usize {
        let t = &self.blocks[p.b].text;
        let upto = &t[..byte_of(t, p.at)];
        upto.unicode_word_indices().next_back().map_or(0, |(i, _)| u16_of(t, i))
    }

    pub(crate) fn word_end(&self, p: Pos) -> usize {
        let t = &self.blocks[p.b].text;
        let from = byte_of(t, p.at);
        t[from..].unicode_word_indices().next().map_or(len16(t), |(i, w)| u16_of(t, from + i + w.len()))
    }

    /// The word (or the run of spaces or signs) a double click takes.
    pub(crate) fn word_at(&self, p: Pos) -> (usize, usize) {
        let t = &self.blocks[p.b].text;
        let at = byte_of(t, p.at).min(t.len());
        let found = t.split_word_bound_indices().find(|(i, w)| at < i + w.len()).or_else(|| t.split_word_bound_indices().next_back());
        found.map_or((0, 0), |(i, w)| (u16_of(t, i), u16_of(t, i + w.len())))
    }

    /// ← and →, by a letter, a word or to the end of the row.
    pub fn move_horizontal(&mut self, dir: isize, word: bool, line: bool, extend: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !extend && !word && !line && let Some((a, z)) = self.selection() {
            self.goal_x = None;
            self.set_caret(if dir < 0 { a } else { z }, false);
            return self.finish_move(window, cx);
        }
        let b = self.caret.b;
        let text = &self.blocks[b].text;
        let at_edge = if dir < 0 { self.caret.at == 0 } else { self.caret.at >= len16(text) };
        let to = match () {
            _ if line => Pos { b, at: self.row_edge(dir, window) },
            _ if at_edge => match self.textual(b, dir) {
                Some(i) => Pos { b: i, at: if dir < 0 { len16(&self.blocks[i].text) } else { 0 } },
                None => self.caret,
            },
            _ if word => Pos { b, at: if dir < 0 { self.word_start(self.caret) } else { self.word_end(self.caret) } },
            _ => Pos { b, at: if dir < 0 { prev(text, self.caret.at) } else { next(text, self.caret.at) } },
        };
        self.goal_x = None;
        self.set_caret(to, extend);
        self.finish_move(window, cx);
    }

    /// The start or the end of the row the caret is on.
    fn row_edge(&mut self, dir: isize, window: &mut Window) -> usize {
        let s = self.shaped(self.caret.b, window);
        let real = &self.blocks[self.caret.b].text;
        let row = s.row_of(real, self.caret.at);
        let Some(&(_, from, to)) = s.rows.get(row) else { return self.caret.at };
        let at = |shown: usize| u16_of(real, s.map.to_real(real, shown));
        if dir < 0 {
            return at(from);
        }
        // Where a line wraps, the place after its last letter belongs to the next row.
        let wraps = s.rows.get(row + 1).is_some_and(|n| n.1 == to);
        if wraps { prev(real, at(to)) } else { at(to) }
    }

    /// ↑ and ↓ by a row, or by a page.
    pub fn move_vertical(&mut self, dir: isize, page: bool, extend: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !extend && let Some((a, z)) = self.selection() {
            self.set_caret(if dir < 0 { a } else { z }, false);
        }
        let (x, y, lh) = self.place_of(self.caret, window);
        let x = *self.goal_x.get_or_insert(x);
        let to = if page {
            let step = (f32::from(self.area.size.height) - 40.0 * self.unit).max(lh);
            self.text_near(x, y + lh * 0.5 + dir as f32 * step, window)
        } else {
            self.row_beside(dir, x, window)
        };
        self.set_caret(to, extend);
        self.finish_move(window, cx);
    }

    /// The place at `x` one row up or down: in this block, else in the next one with text.
    fn row_beside(&mut self, dir: isize, x: f32, window: &mut Window) -> Pos {
        let b = self.caret.b;
        let s = self.shaped(b, window);
        let row = s.row_of(&self.blocks[b].text, self.caret.at) as isize + dir;
        if row >= 0 && (row as usize) < s.rows.len() {
            return self.on_row(b, row as usize, x, window);
        }
        match self.textual(b, dir) {
            Some(i) => {
                let last = self.shaped(i, window).rows.len().saturating_sub(1);
                self.on_row(i, if dir < 0 { last } else { 0 }, x, window)
            }
            None => Pos { b, at: if dir < 0 { 0 } else { len16(&self.blocks[b].text) } },
        }
    }

    fn on_row(&mut self, b: usize, row: usize, x: f32, window: &mut Window) -> Pos {
        let s = self.shaped(b, window);
        let text = &self.blocks[b].text;
        let g = geom(&self.blocks[b], self.unit, b == 0);
        let y = s.rows.get(row).map_or(0.0, |r| r.0) + s.line_h * 0.5;
        Pos { b, at: s.index_at(text, (x - g.x).max(0.0), y) }
    }

    /// The place at x (from the page's left) and y (from the note's top). A block without text is `at` 0.
    pub(crate) fn pos_at(&mut self, x: f32, y: f32, window: &mut Window) -> Pos {
        self.rebuild_tops();
        let i = self.block_at_y(y);
        if !self.blocks[i].has_text() {
            return Pos { b: i, at: 0 };
        }
        let s = self.shaped(i, window);
        self.rebuild_tops();
        let g = geom(&self.blocks[i], self.unit, i == 0);
        Pos { b: i, at: s.index_at(&self.blocks[i].text, (x - g.x).max(0.0), (y - self.tops[i] - g.top - g.pad_t).max(0.0)) }
    }

    /// The nearest place in a text: above the first line its start, under the last its end.
    pub(crate) fn text_near(&mut self, x: f32, y: f32, window: &mut Window) -> Pos {
        if y < 0.0 {
            return Pos { b: self.first_text(), at: 0 };
        }
        if y >= self.total() {
            return self.last_place();
        }
        let p = self.pos_at(x, y, window);
        if self.blocks[p.b].has_text() {
            return p;
        }
        match (self.textual(p.b, -1), self.textual(p.b, 1)) {
            (Some(b), _) => Pos { b, at: len16(&self.blocks[b].text) },
            (_, Some(b)) => Pos { b, at: 0 },
            _ => p,
        }
    }

    pub(crate) fn first_text(&self) -> usize {
        self.blocks.iter().position(|b| b.has_text()).unwrap_or(0)
    }

    pub(crate) fn last_place(&self) -> Pos {
        let b = self.blocks.iter().rposition(|b| b.has_text()).unwrap_or(self.blocks.len() - 1);
        Pos { b, at: len16(&self.blocks[b].text) }
    }

    pub(crate) fn finish_move(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.slash = None;
        self.hover = None;
        self.reveal(window);
        self.caret_moved(cx);
        cx.notify();
    }

    /// The text of the caret's block; asked again (or with all of it selected already), every block.
    pub fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let b = self.caret.b;
        let n = len16(&self.blocks[b].text);
        let whole = self.bsel.is_some() || self.across().is_some() || self.first_a == Some(b) || self.selection().is_some_and(|(a, z)| a.at == 0 && z.at == n);
        self.slash = None;
        if whole || !self.blocks[b].has_text() {
            self.clear_selection();
            self.bsel = Some((0, self.blocks.len() - 1));
            orbiterm_ui::announce::announce(orbiterm_base::t("notes.selectedAll"), orbiterm_ui::announce::Weight::Soon, cx);
            return cx.notify();
        }
        self.anchor = Some(Pos { b, at: 0 });
        self.caret.at = n;
        self.link_off = false;
        self.finish_move(window, cx);
        self.first_a = Some(b);
    }

    /// Esc: puts away what is open, lets go of a selection, else gives the keyboard back.
    pub fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.slash.take().is_some() || self.capsule.take().is_some() {
            cx.notify();
        } else if self.find.is_some() {
            self.close_find(window, cx);
        } else if self.bsel.is_some() || self.across().is_some() {
            self.let_go(false, window, cx);
        } else {
            cx.emit(EditorEvent::Leave);
        }
    }

    /// Takes the caret to where somebody else's is.
    pub fn jump_to(&mut self, block_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self.index.get(block_id).copied() {
            self.set_caret(Pos { b: i, at: 0 }, false);
            self.finish_move(window, cx);
        }
    }
}

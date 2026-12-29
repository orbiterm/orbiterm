//! What changes the note's text: typing, deleting, Enter, indent, moving blocks, hiding.

use super::{EditorEvent, NoteEditor, Pos};
use gpui::*;
use orbiterm_notes::document::{is_known, Block, Focus, NoteDoc};
use orbiterm_notes::util::{byte_of, len16};
use orbiterm_notes::{editor as ops, secrets};
use std::ops::Range;

/// A stretch of a block's text: the block, from, to.
pub(crate) type Span = (usize, usize, usize);

impl NoteEditor {
    /// Changes the document. None when the note can't be written in now.
    pub(crate) fn edit<R>(&mut self, f: impl FnOnce(&mut NoteDoc) -> R) -> Option<R> {
        let at = self.selection().map_or(self.caret, |(a, _)| a);
        self.edit_from(at, f)
    }

    /// The same; undone, the caret goes to `at`.
    fn edit_from<R>(&mut self, at: Pos, f: impl FnOnce(&mut NoteDoc) -> R) -> Option<R> {
        if self.locked() {
            return None;
        }
        let focus = self.blocks.get(at.b).map(|b| Focus { id: b.id.clone(), at: at.at });
        self.lib.with_doc(&self.id, |d| {
            d.remember_focus(focus);
            f(d)
        })
    }

    /// An operation that moves blocks about: the blocks are read again, the caret goes where it says.
    pub(crate) fn structural(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut NoteDoc) -> Option<Focus>) {
        let Some(focus) = self.edit(f) else { return };
        self.reload();
        self.go(focus);
        self.after_edit(cx);
    }

    pub(crate) fn go(&mut self, f: Option<Focus>) {
        let Some(f) = f else { return };
        if let Some(i) = self.index.get(&f.id).copied() {
            self.set_caret(Pos { b: i, at: f.at.min(len16(&self.blocks[i].text)) }, false);
        }
    }

    pub(crate) fn after_edit(&mut self, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.capsule = None;
        self.hover = None;
        self.typed_at = Some(std::time::Instant::now());
        self.place_others();
        self.files_changed(cx);
        cx.emit(EditorEvent::Edited);
        self.caret_moved(cx);
        cx.notify();
    }

    /// The selection across blocks goes; the caret waits where they meet. With `typed` what is typed there is the same step.
    pub(crate) fn cut_across(&mut self, typed: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((a, z)) = self.across() else { return };
        if self.locked() {
            return;
        }
        self.lib.typed();
        let (ida, idz) = (self.blocks[a.b].id.clone(), self.blocks[z.b].id.clone());
        self.edit_from(a, |d| {
            d.stop_capturing();
            if typed {
                d.typing();
            }
            ops::take_out(d, (&ida, a.at), (&idz, z.at));
        });
        self.reload();
        self.set_caret(a, false);
        self.after_edit(cx);
        self.reveal(window);
    }

    /// Typing: the selection is replaced by `s`.
    pub fn type_text(&mut self, s: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.insert_text(None, s, false, window, cx);
    }

    /// `range` of the caret's block (else the letters not settled, else the selection) becomes `s`. With `mark` the letters are
    /// an input method's, not settled yet.
    pub(crate) fn insert_text(&mut self, range: Option<Range<usize>>, s: &str, mark: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        if self.bsel.is_some() {
            // What is typed over whole blocks lets go of them and isn't written.
            return self.let_go(false, window, cx);
        }
        if range.is_none() && self.marked.is_none() && self.across().is_some() {
            self.cut_across(!s.is_empty(), window, cx);
            if s.is_empty() {
                return;
            }
        }
        let b = self.caret.b;
        if !self.blocks[b].has_text() {
            return;
        }
        let range = range.or_else(|| self.marked.clone()).unwrap_or_else(|| self.selection().map_or(self.caret.at..self.caret.at, |(a, z)| a.at..z.at));
        let n = len16(&self.blocks[b].text);
        let from = range.start.min(n);
        let to = range.end.clamp(from, n);
        if s.is_empty() && from == to && !mark {
            self.marked = None;
            return;
        }
        let id = self.blocks[b].id.clone();
        self.lib.typed();
        self.edit(|d| {
            d.typing();
            d.text_replace(&id, from, to, s);
        });
        self.reload_block(b);
        let end = if mark { from + len16(s) } else { self.drop_empty_links(b, from + len16(s)) };
        self.set_caret(Pos { b, at: end }, false);
        self.marked = (mark && !s.is_empty()).then_some(from..end);
        // Markdown's markers at a plain block's start, and the "/" menu.
        if !mark && self.blocks[b].kind == "p" && matches!(s, " " | "`" | "-") && end <= 4 {
            let f = self.edit(|d| ops::marker(d, &id, end));
            if let Some(Some(f)) = f {
                self.reload();
                self.go(Some(f));
            }
        }
        self.update_slash();
        self.after_edit(cx);
        self.reveal(window);
    }

    /// Named links emptied of their words go whole; where the caret at `at` is after that.
    fn drop_empty_links(&mut self, b: usize, mut at: usize) -> usize {
        if self.blocks[b].kind == "code" {
            return at;
        }
        let empty = orbiterm_notes::markdown::empty_links(&self.blocks[b].text);
        if empty.is_empty() {
            return at;
        }
        let id = self.blocks[b].id.clone();
        for (s, e) in empty.into_iter().rev() {
            self.edit(|d| d.text_delete(&id, s, e - s));
            at = if at > e { at - (e - s) } else { at.min(s) };
        }
        self.reload_block(b);
        at
    }

    /// The blocks that light up go; the caret waits where they were.
    pub(crate) fn clear_blocks(&mut self, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        let Some((a, z)) = self.bsel.take() else { return };
        let ids: Vec<String> = self.blocks[a..=z].iter().map(|b| b.id.clone()).collect();
        let made = self.edit_from(Pos { b: a, at: 0 }, |d| {
            d.stop_capturing();
            d.remove(&ids);
            let list = d.list();
            let at = list.iter().skip(a.min(list.len().saturating_sub(1))).find(|b| b.has_text()).or_else(|| list.iter().rev().find(|b| b.has_text()));
            match at {
                Some(b) => Some(b.id.clone()),
                None => d.insert(list.last().map(|b| b.id.as_str()), &[Block::new("p", "")]).pop(),
            }
        });
        self.reload();
        self.go(made.flatten().map(|id| Focus { id, at: 0 }));
        self.after_edit(cx);
    }

    /// A selection of blocks, or one across blocks, let go: the caret at its start or its end.
    pub(crate) fn let_go(&mut self, start: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (a, z) = match (self.bsel, self.selection()) {
            (Some((a, z)), _) => {
                let from = (a..self.blocks.len()).find(|i| self.blocks[*i].has_text()).or_else(|| self.textual(a, -1));
                let to = (0..=z).rev().find(|i| self.blocks[*i].has_text()).or_else(|| self.textual(z, 1));
                let (Some(from), Some(to)) = (from, to) else {
                    self.clear_selection();
                    return cx.notify();
                };
                (Pos { b: from, at: 0 }, Pos { b: to, at: len16(&self.blocks[to].text) })
            }
            (None, Some(s)) => s,
            _ => return,
        };
        self.set_caret(if start { a } else { z }, false);
        self.goal_x = None;
        self.finish_move(window, cx);
    }

    pub fn enter(&mut self, soft: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        let b = &self.blocks[self.caret.b];
        if !b.has_text() {
            return;
        }
        if soft {
            return self.insert_text(None, "\n", false, window, cx);
        }
        let id = b.id.clone();
        let (a, z) = self.selection().unwrap_or((self.caret, self.caret));
        self.slash = None;
        self.structural(cx, |d| ops::enter(d, &id, a.at, z.at));
        self.reveal(window);
    }

    pub fn backspace(&mut self, word: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.selection().is_some() {
            return self.insert_text(None, "", false, window, cx);
        }
        let b = &self.blocks[self.caret.b];
        if self.caret.at == 0 {
            let id = b.id.clone();
            self.slash = None;
            self.structural(cx, |d| ops::backspace(d, &id));
            return self.reveal(window);
        }
        let from = if word { self.word_start(self.caret) } else { super::moves::prev(&b.text, self.caret.at) };
        self.insert_text(Some(from..self.caret.at), "", false, window, cx);
    }

    pub fn delete_forward(&mut self, word: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.selection().is_some() {
            return self.insert_text(None, "", false, window, cx);
        }
        let b = &self.blocks[self.caret.b];
        if self.caret.at >= len16(&b.text) {
            let id = b.id.clone();
            self.structural(cx, |d| ops::delete_forward(d, &id));
            return self.reveal(window);
        }
        let to = if word { self.word_end(self.caret) } else { super::moves::next(&b.text, self.caret.at) };
        self.insert_text(Some(self.caret.at..to), "", false, window, cx);
    }

    /// Tab and Shift+Tab: two spaces in code, else a level in or out.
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

    /// The same for the blocks that light up; they stay selected.
    pub(crate) fn indent_blocks(&mut self, by: i32, cx: &mut Context<Self>) {
        let Some((a, z)) = self.bsel else { return };
        let todo: Vec<(String, u8)> = self.blocks[a..=z]
            .iter()
            .filter(|b| is_known(&b.kind) && !matches!(b.kind.as_str(), "h1" | "h2" | "h3" | "code" | "divider"))
            .map(|b| (b.id.clone(), (b.indent as i32 + by).clamp(0, 4) as u8))
            .collect();
        self.edit(|d| {
            d.stop_capturing();
            for (id, n) in &todo {
                d.set_indent(id, *n);
            }
        });
        self.reload();
        self.after_edit(cx);
    }

    pub fn undo(&mut self, redo: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        // The step the other way brings the caret back to where it is now.
        let focus = self.blocks.get(self.caret.b).map(|b| Focus { id: b.id.clone(), at: self.caret.at });
        self.lib.with_doc(&self.id, |d| d.remember_focus(focus));
        let f = if redo { self.lib.redo(&self.id) } else { self.lib.undo(&self.id) };
        let Some(f) = f else { return };
        self.slash = None;
        self.marked = None;
        self.clear_selection();
        self.reload();
        self.go(f);
        self.after_edit(cx);
        self.reveal(window);
    }

    /// The block made another kind (the "/" menu).
    pub(crate) fn retype(&mut self, kind: &str, cx: &mut Context<Self>) {
        let (id, at) = (self.blocks[self.caret.b].id.clone(), self.caret.at);
        self.structural(cx, |d| ops::retype(d, &id, kind, at));
    }

    pub fn toggle_todo(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(b) = self.blocks.get(i).filter(|b| b.kind == "todo") else { return };
        let (id, on) = (b.id.clone(), !b.checked);
        self.edit(|d| {
            d.stop_capturing();
            d.set_checked(&id, on);
        });
        self.reload_block(i);
        self.after_edit(cx);
    }

    pub fn remove_block(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(b) = self.blocks.get(i) else { return };
        let id = b.id.clone();
        self.edit(|d| {
            d.stop_capturing();
            d.remove(std::slice::from_ref(&id));
            d.never_empty();
        });
        self.reload();
        self.after_edit(cx);
    }

    // ---------- moving blocks ----------

    /// A block and the ones that go with it: from `i` to the end of those indented more than it (end excluded).
    pub(crate) fn unit_of(&self, i: usize) -> (usize, usize) {
        let ind = self.blocks[i].indent;
        let z = self.blocks[i + 1..].iter().position(|b| b.indent <= ind).map_or(self.blocks.len(), |n| i + 1 + n);
        (i, z)
    }

    /// The blocks `unit` put before block `slot` of the note as it is now (`blocks.len()`: at the end).
    pub(crate) fn move_unit(&mut self, unit: (usize, usize), slot: usize, cx: &mut Context<Self>) {
        let (a, z) = unit;
        if slot >= a && slot <= z || self.locked() {
            return;
        }
        let ids: Vec<String> = self.blocks[a..z].iter().map(|b| b.id.clone()).collect();
        let after = slot.checked_sub(1).map(|i| self.blocks[i].id.clone());
        self.edit(|d| {
            d.stop_capturing();
            d.move_blocks(&ids, after.as_deref());
        });
        self.reload();
        self.after_edit(cx);
    }

    /// The block (with what is under it) one place up or down, past the whole of its neighbour (⌥⇧↑ ↓).
    pub(crate) fn move_by(&mut self, dir: i32, window: &mut Window, cx: &mut Context<Self>) {
        let (a, z) = self.unit_of(self.caret.b);
        let slot = if dir < 0 {
            // The neighbour above is the nearest block that isn't indented more than this one.
            let ind = self.blocks[a].indent;
            let Some(up) = (0..a).rev().find(|i| self.blocks[*i].indent <= ind) else { return };
            up
        } else {
            if z >= self.blocks.len() {
                return;
            }
            self.unit_of(z).1
        };
        self.move_unit((a, z), slot, cx);
        self.reveal(window);
    }

    // ---------- hidden text ----------

    /// What a hide or a show would touch: the selection, a block at a time, else the masked value the caret is in.
    pub(crate) fn hide_spans(&self) -> Vec<Span> {
        if self.bsel.is_some() {
            return Vec::new();
        }
        if let Some((a, z)) = self.selection() {
            return (a.b..=z.b)
                .filter(|i| self.blocks[*i].has_text())
                .map(|i| (i, if i == a.b { a.at } else { 0 }, if i == z.b { z.at } else { len16(&self.blocks[i].text) }))
                .filter(|(_, s, e)| e > s)
                .collect();
        }
        let b = &self.blocks[self.caret.b];
        secrets::run_at(&b.text, &b.hide, &b.show, self.caret.at).map(|(s, e, _)| (self.caret.b, s, e)).into_iter().collect()
    }

    pub(crate) fn all_masked(&self, spans: &[Span]) -> bool {
        let list: Vec<_> = spans.iter().map(|(i, s, e)| (&self.blocks[*i], *s, *e)).map(|(b, s, e)| (b.text.as_str(), b.hide.as_slice(), b.show.as_slice(), s, e)).collect();
        secrets::all_masked(&list)
    }

    /// Hidden (or shown) for everyone who has the note. Shown is plain, and a password the notes would hide is kept shown too.
    pub(crate) fn set_hidden(&mut self, spans: &[Span], hide: bool, cx: &mut Context<Self>) {
        let todo: Vec<(String, String, usize, usize)> = spans.iter().map(|(i, s, e)| (self.blocks[*i].id.clone(), self.blocks[*i].text.clone(), *s, *e)).collect();
        if todo.is_empty() {
            return;
        }
        self.edit(|d| {
            d.stop_capturing();
            for (id, text, s, e) in &todo {
                d.set_hidden(id, *s, *e, hide.then_some(true));
                if hide {
                    continue;
                }
                for &(ss, ee) in secrets::secrets_in(text).iter().filter(|(ss, ee)| ss < e && ee > s) {
                    d.set_hidden(id, ss.max(*s), ee.min(*e), Some(false));
                }
            }
        });
        self.reload();
        self.after_edit(cx);
    }

    /// ⌘⇧H: hidden, or shown when all of it is hidden.
    pub fn toggle_hidden(&mut self, cx: &mut Context<Self>) {
        let spans = self.hide_spans();
        let hide = !self.all_masked(&spans);
        self.set_hidden(&spans, hide, cx);
    }

    /// The start of the line the caret is on (⌘⌫ deletes to there).
    pub(crate) fn line_start(&self) -> usize {
        let text = &self.blocks[self.caret.b].text;
        let upto = &text[..byte_of(text, self.caret.at)];
        len16(&upto[..upto.rfind('\n').map_or(0, |i| i + 1)])
    }
}

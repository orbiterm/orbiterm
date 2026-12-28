//! The keys of the editor, and the system's text input (typing, accents, input methods).

use super::{NoteEditor, Pos};
use gpui::*;
use orbiterm_notes::util::{byte_of, len16, slice16};
use std::ops::Range;

impl NoteEditor {
    pub(crate) fn key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let m = &k.modifiers;
        let key = k.key.as_str();
        let mod_ = m.secondary(cx);
        // The find and link boxes take their own keys.
        if self.bar.is_some() && !self.focus.is_focused(window) {
            if key == "escape" {
                self.bar = None;
                self.focus(window, cx);
                cx.notify();
                cx.stop_propagation();
            }
            return;
        }
        if self.marked.is_some() && matches!(key, "enter" | "backspace" | "left" | "right" | "up" | "down" | "escape" | "tab") && !mod_ {
            // An input method has the keys while its text is not settled.
            return;
        }
        if self.slash.is_some() && self.slash_key(key, window, cx) {
            cx.stop_propagation();
            return;
        }
        if mod_ && !m.alt {
            let handled = match key {
                "a" if !m.shift => {
                    self.select_all(window, cx);
                    true
                }
                "z" => {
                    self.undo(m.shift, window, cx);
                    true
                }
                "y" if !m.shift => {
                    self.undo(true, window, cx);
                    true
                }
                "c" if !m.shift => {
                    match self.secret_at_caret() {
                        Some(v) => cx.write_to_clipboard(ClipboardItem::new_string(v)),
                        None => self.copy(false, window, cx),
                    }
                    true
                }
                "x" if !m.shift => {
                    self.copy(true, window, cx);
                    true
                }
                "v" if !m.shift => {
                    self.paste(window, cx);
                    true
                }
                "h" if m.shift => {
                    self.toggle_hidden(cx);
                    true
                }
                "k" if !m.shift => {
                    self.open_link(window, cx);
                    true
                }
                "f" if !m.shift => {
                    self.open_find(window, cx);
                    true
                }
                "g" => {
                    self.find_step(if m.shift { -1 } else { 1 }, window, cx);
                    true
                }
                "enter" => {
                    self.enter(true, window, cx);
                    true
                }
                "up" if !m.shift => {
                    self.set_caret(Pos { b: self.textual_first(), at: 0 }, false);
                    self.finish_move(window, cx);
                    true
                }
                "down" if !m.shift => {
                    let b = self.textual_last();
                    self.set_caret(Pos { b, at: len16(&self.blocks[b].text) }, false);
                    self.finish_move(window, cx);
                    true
                }
                "left" | "right" => {
                    self.move_horizontal(if key == "left" { -1 } else { 1 }, false, true, m.shift, window, cx);
                    true
                }
                "backspace" => {
                    // To the start of the line.
                    let from = self.row_start();
                    if from < self.caret.at {
                        self.insert_text(Some(from..self.caret.at), "", false, window, cx);
                    }
                    true
                }
                _ => false,
            };
            if handled {
                cx.stop_propagation();
                return;
            }
            if !matches!(key, "left" | "right" | "up" | "down") {
                return;
            }
        }
        // ⌥⇧↑ and ⌥⇧↓ take the block one place up or down.
        if m.alt && m.shift && !m.platform && !m.control && matches!(key, "up" | "down") {
            self.move_by(if key == "up" { -1 } else { 1 }, cx);
            cx.stop_propagation();
            return;
        }
        let word = m.alt;
        match key {
            "enter" => self.enter(m.shift, window, cx),
            "backspace" => self.backspace(word, window, cx),
            "delete" => self.delete_forward(word, window, cx),
            "tab" => {
                if self.bsel.is_some() {
                    self.shift_blocks(if m.shift { -1 } else { 1 }, cx);
                } else {
                    self.indent(if m.shift { -1 } else { 1 }, window, cx)
                }
            }
            "escape" => self.escape(cx),
            "left" => self.move_horizontal(-1, word, false, m.shift, window, cx),
            "right" => self.move_horizontal(1, word, false, m.shift, window, cx),
            "up" => self.move_vertical(-1, false, m.shift, window, cx),
            "down" => self.move_vertical(1, false, m.shift, window, cx),
            "pageup" => self.move_vertical(-1, true, m.shift, window, cx),
            "pagedown" => self.move_vertical(1, true, m.shift, window, cx),
            "home" => self.move_horizontal(-1, false, true, m.shift, window, cx),
            "end" => self.move_horizontal(1, false, true, m.shift, window, cx),
            _ => {
                // Typing goes to the system's text input.
                if self.bsel.is_some() && k.key_char.is_some() && !mod_ {
                    // A letter typed over selected blocks lets go of them first and isn't written over them.
                    self.bsel = None;
                }
                return;
            }
        }
        cx.stop_propagation();
    }

    fn textual_first(&self) -> usize {
        self.blocks.iter().position(|b| b.has_text()).unwrap_or(0)
    }

    fn textual_last(&self) -> usize {
        self.blocks.iter().rposition(|b| b.has_text()).unwrap_or(0)
    }

    fn row_start(&mut self) -> usize {
        let text = &self.blocks[self.caret.b].text;
        let upto = slice16(text, 0, self.caret.at);
        len16(&upto[..upto.rfind('\n').map_or(0, |i| i + 1)])
    }

    fn shift_blocks(&mut self, by: i32, cx: &mut Context<Self>) {
        let Some((a, z)) = self.bsel else { return };
        let ids: Vec<String> = self.blocks[a..=z].iter().filter(|b| b.has_text()).map(|b| b.id.clone()).collect();
        self.edit(|d| {
            d.stop_capturing();
            for id in &ids {
                if let Some(b) = d.list().into_iter().find(|b| b.id == *id) {
                    d.set_indent(id, (b.indent as i32 + by).clamp(0, 4) as u8);
                }
            }
        });
        self.reload();
        self.after_edit(cx);
    }
}

/// The system's text input works on the text of the block the caret is in.
impl EntityInputHandler for NoteEditor {
    fn text_for_range(&mut self, range: Range<usize>, adjusted: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        let text = &self.blocks.get(self.caret.b)?.text;
        let n = len16(text);
        let r = range.start.min(n)..range.end.min(n);
        *adjusted = Some(r.clone());
        Some(slice16(text, r.start, r.end).to_owned())
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        let (s, e, rev) = match self.selection() {
            Some((a, z)) if a.b == z.b && a.b == self.caret.b => (a.at, z.at, self.anchor.is_some_and(|x| x > self.caret)),
            _ => (self.caret.at, self.caret.at, false),
        };
        Some(UTF16Selection { range: s..e, reversed: rev })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.clone()
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked = None;
    }

    fn replace_text_in_range(&mut self, range: Option<Range<usize>>, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only || self.waiting {
            return;
        }
        let multi_line = text.contains('\n');
        if multi_line && self.marked.is_none() {
            // Several lines at once are a paste.
            cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
            self.paste(window, cx);
            return;
        }
        self.insert_text(range, text, false, window, cx);
        self.marked = None;
    }

    fn replace_and_mark_text_in_range(&mut self, range: Option<Range<usize>>, text: &str, selected: Option<Range<usize>>, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only || self.waiting {
            return;
        }
        let was = self.marked.clone();
        let start = range.as_ref().map(|r| r.start).or(was.as_ref().map(|r| r.start)).unwrap_or(self.caret.at);
        self.insert_text(range, text, !text.is_empty(), window, cx);
        if text.is_empty() {
            self.marked = None;
        }
        if let Some(s) = selected
            && !text.is_empty() {
                let at = start + s.end.min(len16(text));
                self.caret.at = at.min(len16(&self.blocks[self.caret.b].text));
            }
    }

    fn bounds_for_range(&mut self, range: Range<usize>, element: Bounds<Pixels>, window: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let p = Pos { b: self.caret.b, at: range.start };
        let (x, y, lh) = self.place_of(p, window);
        let u = Self::unit(window);
        Some(Bounds::new(point(element.origin.x + px(self.pad.3 * u + x), element.origin.y + px(self.pad.0 * u + y - self.scroll)), size(px(2.0), px(lh))))
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.caret.at)
    }
}

#[allow(dead_code)]
fn bytes(s: &str, at: usize) -> usize {
    byte_of(s, at)
}

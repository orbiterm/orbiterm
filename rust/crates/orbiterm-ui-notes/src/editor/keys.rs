//! The keys of the editor, and the system's text input (typing, accents, input methods).

use super::{NoteEditor, Pos};
use gpui::*;
use orbiterm_notes::util::{len16, slice16};
use std::ops::Range;

const MAC: bool = cfg!(target_os = "macos");

impl NoteEditor {
    pub(crate) fn key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let m = k.modifiers;
        let key = k.key.as_str();
        // The find and link boxes have their own keys; Escape puts them away.
        if !self.focus.is_focused(window) {
            if key == "escape" && (self.link.is_some() || self.find.is_some()) {
                if self.link.is_some() { self.close_link(window, cx) } else { self.close_find(window, cx) }
                cx.stop_propagation();
            }
            return;
        }
        let main = m.secondary(cx);
        // An input method has the keys while its text is not settled.
        if self.marked.is_some() && !main {
            return;
        }
        if self.slash.is_some() && !main && self.slash_key(key, window, cx) {
            return cx.stop_propagation();
        }
        let taken = if main && !m.alt && self.main_key(key, m.shift, window, cx) {
            true
        } else if self.bsel.is_some() || self.across().is_some() && !m.shift {
            self.wide_key(k, main, window, cx)
        } else {
            self.plain_key(key, m, main, window, cx)
        };
        if taken {
            cx.stop_propagation();
        }
    }

    /// The keys held with ⌘ (Ctrl on Windows).
    fn main_key(&mut self, key: &str, shift: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match (key, shift) {
            ("a", false) => self.select_all(window, cx),
            ("z", _) => self.undo(shift, window, cx),
            ("y", false) => self.undo(true, window, cx),
            ("c", false) => self.copy(false, window, cx),
            ("x", false) => self.copy(true, window, cx),
            ("v", _) => self.paste(window, cx),
            ("h", true) => self.toggle_hidden(cx),
            ("k", false) => self.open_link(window, cx),
            ("f", false) => self.open_find(window, cx),
            ("g", _) => self.find_step(if shift { -1 } else { 1 }, window, cx),
            _ => return false,
        }
        true
    }

    /// The keys while whole blocks, or a text across blocks, are selected.
    fn wide_key(&mut self, k: &Keystroke, main: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let m = k.modifiers;
        match k.key.as_str() {
            "backspace" | "delete" if self.bsel.is_some() => self.clear_blocks(cx),
            "backspace" | "delete" => self.cut_across(window, cx),
            "tab" if self.bsel.is_some() => self.indent_blocks(if m.shift { -1 } else { 1 }, cx),
            "up" | "left" | "home" | "pageup" => self.let_go(true, window, cx),
            "escape" | "down" | "right" | "end" | "pagedown" | "enter" | "tab" => self.let_go(false, window, cx),
            // Letters come through the text input, which knows about the selection.
            _ => return main && k.key.len() > 1,
        }
        true
    }

    fn plain_key(&mut self, key: &str, m: Modifiers, main: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let back = if m.shift { -1 } else { 1 };
        // A word at a time: ⌥ on the Mac, Ctrl on Windows.
        let word = if MAC { m.alt } else { m.control };
        if m.alt && m.shift && !m.platform && !m.control && matches!(key, "up" | "down") {
            self.move_by(if key == "up" { -1 } else { 1 }, window, cx);
            return true;
        }
        if MAC && m.platform {
            match key {
                "up" | "down" => {
                    let to = if key == "up" { Pos { b: self.first_text(), at: 0 } } else { self.last_place() };
                    self.set_caret(to, m.shift);
                    self.finish_move(window, cx);
                }
                "left" => self.move_horizontal(-1, false, true, m.shift, window, cx),
                "right" => self.move_horizontal(1, false, true, m.shift, window, cx),
                "enter" => self.enter(false, window, cx),
                "backspace" => {
                    let from = self.line_start();
                    if self.selection().is_none() && from < self.caret.at {
                        self.insert_text(Some(from..self.caret.at), "", false, window, cx);
                    } else {
                        self.backspace(false, window, cx);
                    }
                }
                _ => return false,
            }
            return true;
        }
        if MAC && m.control && !m.alt {
            // The Mac's own text keys.
            match key {
                "a" => self.move_horizontal(-1, false, true, m.shift, window, cx),
                "e" => self.move_horizontal(1, false, true, m.shift, window, cx),
                "b" => self.move_horizontal(-1, false, false, m.shift, window, cx),
                "f" => self.move_horizontal(1, false, false, m.shift, window, cx),
                "p" => self.move_vertical(-1, false, m.shift, window, cx),
                "n" => self.move_vertical(1, false, m.shift, window, cx),
                "h" => self.backspace(false, window, cx),
                "d" => self.delete_forward(false, window, cx),
                "k" => {
                    let b = self.caret.b;
                    let end = len16(&self.blocks[b].text);
                    let line = slice16(&self.blocks[b].text, self.caret.at, end).find('\n').map_or(end, |i| self.caret.at + len16(&slice16(&self.blocks[b].text, self.caret.at, end)[..i]));
                    self.insert_text(Some(self.caret.at..line), "", false, window, cx);
                }
                _ => return false,
            }
            return true;
        }
        match key {
            "enter" => {
                let soft = !main && (m.shift || self.blocks[self.caret.b].kind == "code");
                self.enter(soft, window, cx);
            }
            "backspace" => self.backspace(word, window, cx),
            "delete" => self.delete_forward(word, window, cx),
            "tab" if !main => self.indent(back, window, cx),
            "escape" => self.escape(window, cx),
            "left" => self.move_horizontal(-1, word, false, m.shift, window, cx),
            "right" => self.move_horizontal(1, word, false, m.shift, window, cx),
            "up" => self.move_vertical(-1, false, m.shift, window, cx),
            "down" => self.move_vertical(1, false, m.shift, window, cx),
            "pageup" => self.move_vertical(-1, true, m.shift, window, cx),
            "pagedown" => self.move_vertical(1, true, m.shift, window, cx),
            "home" | "end" if main => {
                let to = if key == "home" { Pos { b: self.first_text(), at: 0 } } else { self.last_place() };
                self.set_caret(to, m.shift);
                self.finish_move(window, cx);
            }
            "home" => self.move_horizontal(-1, false, true, m.shift, window, cx),
            "end" => self.move_horizontal(1, false, true, m.shift, window, cx),
            _ => return false,
        }
        true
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
        let (range, reversed) = match self.selection() {
            Some((a, z)) if a.b == z.b => (a.at..z.at, self.anchor.is_some_and(|x| x > self.caret)),
            _ => (self.caret.at..self.caret.at, false),
        };
        Some(UTF16Selection { range, reversed })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.clone()
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.marked.take().is_some() {
            cx.notify();
        }
    }

    fn replace_text_in_range(&mut self, range: Option<Range<usize>>, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        // Several lines at once (dictation, a service) become blocks as pasted ones do.
        if text.contains('\n') && range.is_none() && self.marked.is_none() {
            return self.paste_text(text, window, cx);
        }
        self.insert_text(range, text, false, window, cx);
    }

    fn replace_and_mark_text_in_range(&mut self, range: Option<Range<usize>>, text: &str, selected: Option<Range<usize>>, window: &mut Window, cx: &mut Context<Self>) {
        self.insert_text(range, text, true, window, cx);
        // The input method's own caret is somewhere in its letters.
        if let (Some(s), Some(m)) = (selected, self.marked.clone()) {
            self.caret.at = (m.start + s.end).min(m.end);
            self.anchor = (s.start < s.end).then_some(Pos { b: self.caret.b, at: (m.start + s.start).min(m.end) });
        }
    }

    fn bounds_for_range(&mut self, range: Range<usize>, _: Bounds<Pixels>, window: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let n = len16(&self.blocks.get(self.caret.b)?.text);
        let (x, y, h) = self.place_of(Pos { b: self.caret.b, at: range.start.min(n) }, window);
        Some(Bounds::new(self.on_window(x, y), size(px(2.0), px(h))))
    }

    fn character_index_for_point(&mut self, at: Point<Pixels>, window: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        let (x, y) = self.local(at);
        let p = self.pos_at(x, y, window);
        (p.b == self.caret.b).then_some(p.at)
    }
}

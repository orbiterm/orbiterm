//! The suggestion box under the cursor: what to offer while typing, and taking one.
use super::*;

/// The list of words under the cursor while a word is typed (Monaco's word-based quick suggestions).
pub(super) struct Sug {
    /// The words of the text.
    pub(super) all: Vec<String>,
    pub(super) words: Vec<String>,
    pub(super) at: usize,
    pub(super) top: usize,
    /// What the wheel has turned of the next row.
    pub(super) wheel: f32,
    /// The word's first byte, and where the cursor is.
    pub(super) start: usize,
    pub(super) cursor: usize,
}

impl FileView {
    /// A letter was typed: the list of words that fit its word, in code (not in comments and strings) of a language that has
    /// colours; a list that is open goes on anywhere.
    pub(super) fn suggest_typed(&mut self, text: &str, window: &Window, cx: &mut Context<Self>) {
        let (before, len) = (self.len, text.len());
        self.len = len;
        let given = self.accepted.take() == Some(len) || self.chord;
        let s = self.state.read(cx);
        let cursor = s.cursor();
        let last = text.get(..cursor).filter(|_| s.selected_range().is_empty()).and_then(|t| t.chars().next_back());
        // One letter more, not two cursors' or a paste's; or, in a word the list is open for, one taken back.
        let step = |c: char| len == before + c.len_utf8() || (self.sug.is_some() && len < before);
        let typed = !given && last.is_some_and(|c| code::is_word(c) && step(c)) && s.presentation().focus_handle().is_focused(window);
        let here = self.sug.is_some() || (self.lang.is_some_and(|l| l.id != "markdown") && self.syntax.borrow().quiet_at(cursor).is_none());
        if !typed || !here {
            self.sug = None;
            return;
        }
        let start = text[..cursor].char_indices().rev().take_while(|(_, c)| code::is_word(*c)).last().map_or(cursor, |(i, _)| i);
        self.words(text, start, cursor);
    }

    /// The list for the word `start..cursor`, from the words kept for it when it is the same word still being typed.
    pub(super) fn words(&mut self, text: &str, start: usize, cursor: usize) {
        let all = match self.sug.take() {
            Some(s) if s.start == start => s.all,
            _ => {
                let end = text[cursor..].find(|c| !code::is_word(c)).map_or(text.len(), |i| cursor + i);
                code::gather(text, cursor, &text[start..end])
            }
        };
        let words = code::pick(&all, &text[start..cursor]);
        self.sug = (!words.is_empty()).then_some(Sug { all, words, at: 0, top: 0, wheel: 0.0, start, cursor });
    }

    /// ⌃Space: the list at the cursor, whether or not something was typed.
    pub(super) fn suggest_now(&mut self, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        let (text, cursor) = (s.text().to_string(), s.cursor());
        if !text.is_char_boundary(cursor) {
            return;
        }
        let start = text[..cursor].char_indices().rev().take_while(|(_, c)| code::is_word(*c)).last().map_or(cursor, |(i, _)| i);
        self.sug = None;
        self.words(&text, start, cursor);
        cx.notify();
    }

    /// The list's keys: up and down, Enter and Tab take the word, Esc closes. True: taken.
    pub(super) fn suggest_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(sug) = self.sug.as_mut() else { return false };
        // Scrolled away with its word: keys don't go to what isn't seen.
        if self.state.read(cx).range_to_bounds(&(sug.start..sug.cursor)).is_none() {
            self.sug = None;
            return false;
        }
        let n = sug.words.len();
        match key {
            "down" | "up" => {
                sug.at = if key == "down" { (sug.at + 1) % n } else { (sug.at + n - 1) % n };
                sug.top = code::suggest_top(sug.top, sug.at);
            }
            "escape" => self.sug = None,
            "enter" | "tab" => {
                let at = sug.at;
                // The word is there as it stands: Enter begins a new line.
                if key == "enter" && self.state.read(cx).text().slice(sug.start..sug.cursor) == sug.words[at].as_str() {
                    self.sug = None;
                    return false;
                }
                self.accept(at, window, cx);
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    /// The word of the list, instead of the one being typed.
    pub(super) fn accept(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sug) = self.sug.take() else { return };
        let Some(word) = sug.words.get(at).cloned() else { return };
        self.state.update(cx, |s, cx| {
            s.set_selected_range(sug.start..sug.cursor, cx);
            s.replace(word, window, cx);
        });
        self.accepted = Some(self.state.read(cx).text().len());
        cx.notify();
    }

    /// The list under the cursor (above it when there is no room below), as high as its words.
    pub(super) fn suggest_box(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let this = cx.weak_entity();
        let take: code::Take = Rc::new(move |at, window, cx| drop(this.update(cx, |this, cx| this.accept(at, window, cx))));
        let sug = self.sug.as_ref()?;
        let s = self.state.read(cx);
        let at = s.range_to_bounds(&(sug.start..sug.cursor))?;
        let (size, line_h) = (look::code_size(), f32::from(s.line_height()?));
        let tall = px(code::suggest_height(sug.words.len(), line_h, look::zoom()));
        // Monaco keeps this much free at the window's edges.
        let edge = look::cpx(22.0);
        let top = if window.viewport_size().height - edge - at.bottom() < tall && at.top() - edge > tall { at.top() - tall } else { at.bottom() };
        let typed = s.text().slice(sug.start..sug.cursor).to_string();
        let list = code::suggest_box(&sug.words, sug.at, sug.top, &typed, (look::code_font(), size, line_h), take)
            // The wheel moves the list's rows, not the text under it.
            .on_scroll(cx.listener(move |this, ev: &ScrollEvent, _, cx| {
                let Some(sug) = this.sug.as_mut() else { return };
                sug.wheel -= ev.delta.pixel_delta(px(line_h)).y / px(line_h);
                let step = sug.wheel.trunc();
                sug.wheel -= step;
                let last = sug.words.len().saturating_sub(code::SUGGEST_ROWS) as isize;
                sug.top = (sug.top as isize + step as isize).clamp(0, last) as usize;
                cx.stop_propagation();
                cx.notify();
            }));
        // At the cursor, and moved in when it would run past the window's edge.
        Some(deferred(anchored().position(point(at.right(), top)).snap_to_window_with_margin(look::cpx(15.0)).child(list)).with_priority(1).into_any_element())
    }
}

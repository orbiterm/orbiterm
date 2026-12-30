//! What is written in the box and the keys of the chat: send, paste, the emoji picker, the suggestions.
use super::*;

pub(super) fn is_nudge(text: &str) -> bool {
    text.trim().eq_ignore_ascii_case("/nudge")
}

impl ChatPage {
    /// Puts text in the box, with the caret after it.
    pub(super) fn write(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let end = text.len();
        self.input.update(cx, |i, cx| {
            i.set_value(text, window, cx);
            i.set_selected_range(end..end, cx);
        });
    }

    pub(super) fn keep_draft(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = &self.shown {
            let d = Draft { text: self.input.read(cx).value().to_string(), code: self.code, lang: self.lang.clone() };
            self.store.update(cx, |m, _| m.set_draft(id, d));
        }
    }

    pub(super) fn set_mode(&mut self, code: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.code = code;
        self.lang.clear();
        self.suggest.clear();
        self.input.update(cx, |i, cx| {
            i.set_submit_on_enter(!code, cx);
            i.set_soft_wrap(!code, window, cx);
            i.set_auto_grow(1, if code { 11 } else { 6 }, cx);
        });
        cx.notify();
    }

    /// Code mode on or off, as its button and "Send as text" do. Text that is there already tells its language.
    pub(super) fn switch_mode(&mut self, code: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.set_mode(code, window, cx);
        let text = self.input.read(cx).value();
        if code && !text.trim().is_empty() {
            match text::guess_ready(&text) {
                Some(lang) => self.lang = lang,
                // Guessed off the window's thread; the language is taken if the box is still in code mode and none was picked.
                None => {
                    self.lang = String::new();
                    cx.spawn(async move |this, cx| {
                        let lang = cx.background_spawn(async move { text::guess_store(&text) }).await;
                        let _ = this.update(cx, |p, cx| {
                            if p.code && p.lang.is_empty() {
                                p.lang = lang;
                                cx.notify();
                            }
                        });
                    })
                    .detach();
                }
            }
        }
        self.keep_draft(cx);
        self.focus_box(window, cx);
    }

    pub(super) fn typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let v = self.input.read(cx).value();
        let max = if self.code { CODE_MAX } else { TEXT_MAX };
        if v.encode_utf16().count() > max {
            self.write(cut(&v, max), window, cx);
        }
        self.look_up(cx);
        self.keep_draft(cx);
        cx.notify();
    }

    /// The emoji whose name is being typed before the caret.
    pub(super) fn look_up(&mut self, cx: &mut Context<Self>) {
        let i = self.input.read(cx);
        let v = i.value();
        let name = v.get(..i.cursor()).filter(|_| !self.code).and_then(emoji::typed_name);
        let found = name.map(emoji::suggest).unwrap_or_default();
        if self.suggest.iter().map(|e| &e.ch).ne(found.iter().map(|e| &e.ch)) {
            self.suggest = found;
            self.suggest_at = 0;
            cx.notify();
        }
    }

    pub(super) fn take_suggestion(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = self.suggest.get(n).copied() else { return };
        let i = self.input.read(cx);
        let to = i.cursor();
        let Some(from) = i.value().get(..to).and_then(|b| b.rfind(':')) else { return };
        Messages::used_emoji(&e.ch);
        self.insert(format!("{} ", e.ch), Some(from..to), window, cx);
    }

    /// Writes into the box where its caret is, or over a stretch of its text.
    pub(super) fn insert(&mut self, text: String, over: Option<std::ops::Range<usize>>, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |i, cx| {
            if let Some(r) = over {
                i.set_selected_range(r, cx);
            }
            i.replace(text, window, cx);
        });
        self.typed(window, cx);
        self.suggest.clear();
    }

    pub(super) fn can_write(&self, cx: &App) -> bool {
        self.shown.as_ref().is_some_and(|id| self.store.read(cx).friend(id).is_some())
    }

    pub(super) fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.shown.clone().filter(|_| self.can_write(cx)) else { return };
        let text = self.input.read(cx).value().to_string();
        if text.trim().is_empty() {
            return;
        }
        if !self.code && is_nudge(&text) {
            self.nudging = true;
            return self.store.update(cx, |m, cx| m.nudge(&id, cx));
        }
        let (code, lang) = (self.code, std::mem::take(&mut self.lang));
        self.write(String::new(), window, cx);
        self.set_mode(false, window, cx);
        self.keep_draft(cx);
        let quote = self.reply.take();
        self.store.update(cx, |m, cx| {
            if code { m.send_code(&id, text.trim_end().trim_start_matches('\n').to_owned(), lang, quote, cx) } else { m.send(&id, text.trim().to_owned(), quote, cx) }
        });
        cx.notify();
    }

    pub(super) fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Code pasted into an empty box goes as code; "Send as text" undoes it.
        let i = self.input.read(cx);
        if self.code || !i.value().trim().is_empty() || !i.focus_handle(cx).is_focused(window) {
            return;
        }
        let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()).filter(|t| text::looks_like_code(t)) else { return };
        cx.stop_propagation();
        self.set_mode(true, window, cx);
        self.write(cut(&text.trim_end().replace("\r\n", "\n"), CODE_MAX), window, cx);
        self.switch_mode(true, window, cx);
    }

    pub(super) fn start_reply(&mut self, m: &Msg, window: &mut Window, cx: &mut Context<Self>) {
        self.reply = Some(Quote { uuid: Some(m.uuid.clone()), who: if m.mine { "me" } else { "them" }.into(), text: text::quote_line(&m.body) });
        self.focus_box(window, cx);
        cx.notify();
    }

    pub(super) fn open_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.suggest.clear();
        let picker = cx.new(|cx| Picker::new(window, cx));
        let subs = [
            // It stays open, for more than one.
            cx.subscribe_in(&picker, window, |this, _, ev: &Picked, window, cx| {
                this.insert(ev.0.clone(), None, window, cx);
                this.focus_box(window, cx);
            }),
            cx.subscribe_in(&picker, window, |this, _, _: &Closed, window, cx| _ = this.close_picker(true, window, cx)),
        ];
        let f = picker.read(cx).focus_handle(cx);
        window.focus(&f, cx);
        self.picker = Some((picker, subs));
        cx.notify();
    }

    pub(super) fn close_picker(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let was = self.picker.take().is_some();
        if was && back {
            self.focus_box(window, cx);
        }
        cx.notify();
        was
    }

    /// The nearest thing first: the card, the emoji, a suggestion, code mode, the reply; then the tab.
    pub(super) fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if layer::has_sheet(window, cx) {
            return false;
        }
        self.hide_card(cx);
        if self.menu.take().is_some() || self.close_picker(true, window, cx) {
        } else if !self.suggest.is_empty() {
            self.suggest.clear();
        } else if self.code {
            self.switch_mode(false, window, cx);
        } else if self.reply.take().is_some() {
        } else if let Some(id) = self.shown.clone().filter(|_| self.own) {
            self.close_tab(&id, cx);
        } else {
            return false;
        }
        cx.notify();
        true
    }

    pub(super) fn enter(&mut self, key: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        if !self.input.read(cx).focus_handle(cx).is_focused(window) {
            return;
        }
        if !self.suggest.is_empty() && !key.shift && !key.secondary {
            self.take_suggestion(self.suggest_at, window, cx);
        } else if if self.code { key.secondary } else { !key.shift } {
            self.send(window, cx);
        } else {
            return;
        }
        cx.stop_propagation();
    }

    pub(super) fn arrow(&mut self, down: bool, cx: &mut Context<Self>) {
        let n = self.suggest.len();
        if n > 0 {
            self.suggest_at = (self.suggest_at + if down { 1 } else { n - 1 }) % n;
            cx.stop_propagation();
            cx.notify();
        }
    }

    pub(super) fn tab_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.input.read(cx).focus_handle(cx).is_focused(window) {
            return;
        }
        if !self.suggest.is_empty() {
            self.take_suggestion(self.suggest_at, window, cx);
        } else if self.code {
            self.insert("  ".into(), None, window, cx);
        } else {
            return;
        }
        cx.stop_propagation();
    }

    pub(super) fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = &ev.keystroke.modifiers;
        let by = match ev.keystroke.key.as_str() {
            "tab" if m.control => if m.shift { -1 } else { 1 },
            "pagedown" if m.control => 1,
            "pageup" if m.control => -1,
            "]" | "}" if m.platform && m.shift => 1,
            "[" | "{" if m.platform && m.shift => -1,
            "w" if m.secondary(cx) && !m.shift && self.own => {
                if let Some(id) = self.shown.clone() {
                    self.close_tab(&id, cx);
                }
                return cx.stop_propagation();
            }
            "escape" => {
                if self.escape(window, cx) {
                    cx.stop_propagation();
                }
                return;
            }
            k @ ("c" | "a") if m.secondary(cx) && !m.shift && self.focus.is_focused(window) => {
                if k == "c" { self.copy(cx) } else { self.select_all(cx) }
                return cx.stop_propagation();
            }
            _ => {
                // Typing anywhere writes in the box.
                if let Some(ch) = ev.keystroke.key_char.as_ref().filter(|ch| !m.control && !m.platform && !m.alt && !ch.chars().any(char::is_control))
                    && self.focus.is_focused(window)
                    && self.can_write(cx)
                {
                    self.focus_box(window, cx);
                    self.insert(ch.clone(), None, window, cx);
                    self.look_up(cx);
                    cx.stop_propagation();
                }
                return;
            }
        };
        self.step(by, window, cx);
        cx.stop_propagation();
    }
}

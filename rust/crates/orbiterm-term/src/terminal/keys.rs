//! The keyboard: a key as the bytes the program expects, and text from an input method.
use super::*;

/// What a key press sends to the program: the key described to libghostty,
/// which encodes it once, in the mode the program asked for (as Ghostty does).
pub(super) fn key_bytes(vt: &mut vt::Vt, ev: &KeyDownEvent) -> Option<Vec<u8>> {
    // GPUI sets this preference on replayed shortcut prefixes too; only
    // Windows' native composition previews defer to the text input handler.
    #[cfg(windows)]
    if ev.prefer_character_input && gpui_windows::is_native_character_input(ev) {
        return None;
    }
    encoded(vt, &ev.keystroke, if ev.is_held { GHOSTTY_KEY_ACTION_REPEAT } else { GHOSTTY_KEY_ACTION_PRESS })
}

/// The Mac's modifiers as SwiftTerm tells the program of them. Option types characters: it is no key of its own, unless it is Meta. The
/// `old` way to tell of keys, without the kitty keyboard protocol, has no name for the others with Return, Delete, Esc and the letters.
#[cfg(target_os = "macos")]
fn told(k: &Keystroke, old: bool) -> Modifiers {
    let mut m = k.modifiers;
    let types = k.key.chars().count() == 1 || k.key == "space";
    if !gpui_macos::option_as_alt().uses_alt(k.option_side) && (m.control || !types) {
        m.alt = false;
    }
    if old {
        match k.key.as_str() {
            "enter" | "backspace" | "escape" => m = Modifiers { alt: m.alt, ..Modifiers::default() },
            "tab" => m.control = false,
            key if m.control && matches!(key.as_bytes(), [b'a'..=b'z']) => m.shift = false,
            _ => {}
        }
    }
    m
}

/// The Mac's editing keys: Shift/Option+Return a new line (ESC CR), Option+Delete a word back (ESC DEL), Option+fn+Delete a word ahead
/// (ESC d), Option+Left/Right a word either way (ESC b, ESC f), also for a program with the kitty protocol, but for Shift+Return. Command
/// with a key the app has no use for says nothing to one without it (`old`).
#[cfg(target_os = "macos")]
fn editing(k: &Keystroke, old: bool) -> Option<&'static [u8]> {
    if k.modifiers.platform {
        return old.then_some(b"");
    }
    match (k.key.as_str(), k.modifiers.shift, k.modifiers.alt) {
        ("enter", true, false) if old => Some(b"\x1b\r"),
        ("enter", false, true) => Some(b"\x1b\r"),
        ("backspace", false, true) => Some(b"\x1b\x7f"),
        ("delete", false, true) => Some(b"\x1bd"),
        ("left", false, true) => Some(b"\x1bb"),
        ("right", false, true) => Some(b"\x1bf"),
        _ => None,
    }
}

/// Control with a key that stands for another one. libghostty leaves these to fixterms, but GPUI drops their control text: a program
/// without the kitty protocol needs them spelled out, negotiated modes keep the chord.
fn aliased(vt: &mut vt::Vt, k: &Keystroke, shift: bool) -> Option<Vec<u8>> {
    let (key, alias) = match k.key.as_str() {
        "[" if !shift => (GHOSTTY_KEY_BRACKET_LEFT, GHOSTTY_KEY_ESCAPE),
        "i" if !shift => (GHOSTTY_KEY_I, GHOSTTY_KEY_TAB),
        "m" if !shift => (GHOSTTY_KEY_M, GHOSTTY_KEY_ENTER),
        "-" | "_" => {
            let shifted = shift || k.key == "_";
            let text = if shifted { "_" } else { "-" };
            return Some(control_alias_bytes(vt, GHOSTTY_KEY_MINUS, text, shifted, vec![0x1f]));
        }
        _ => return None,
    };
    let legacy = vt.encode_key(GHOSTTY_KEY_ACTION_PRESS, alias, 0, 0, None, None);
    Some(control_alias_bytes(vt, key, &k.key, false, legacy))
}

/// The modifiers `m` in libghostty's bits, with the side of the Option key `k` was typed with.
fn held_down(_k: &Keystroke, m: Modifiers) -> GhosttyMods {
    let all = [(m.shift, GHOSTTY_MODS_SHIFT), (m.control, GHOSTTY_MODS_CTRL), (m.alt, GHOSTTY_MODS_ALT), (m.platform, GHOSTTY_MODS_SUPER)];
    let mods = all.iter().filter(|(on, _)| *on).fold(0, |mods, (_, bit)| mods | *bit as GhosttyMods);
    #[cfg(target_os = "macos")]
    if m.alt
        && (_k.option_side == Some(gpui::OptionSide::Right)
            || (_k.option_side == Some(gpui::OptionSide::Both) && gpui_macos::option_as_alt() == gpui_macos::OptionAsAlt::Right))
    {
        return mods | GHOSTTY_MODS_ALT_SIDE as GhosttyMods;
    }
    mods
}

/// A key going down, held or up, as the bytes the program expects.
pub(super) fn encoded(vt: &mut vt::Vt, k: &Keystroke, action: GhosttyKeyAction) -> Option<Vec<u8>> {
    let old = vt.kitty_keyboard_flags() == 0;
    #[cfg(not(target_os = "macos"))]
    let m = k.modifiers;
    #[cfg(target_os = "macos")]
    let m = told(k, old);
    #[cfg(target_os = "macos")]
    if !k.modifiers.control && action != GHOSTTY_KEY_ACTION_RELEASE && let Some(bytes) = editing(k, old) {
        return Some(bytes.to_vec());
    }
    if !vt.win32.on && old && m.control && !m.alt && !m.platform && !m.function && let Some(bytes) = aliased(vt, k, m.shift) {
        return Some(bytes);
    }
    if vt.win32.on && old {
        if k.key == "enter" && (m.shift || m.control || m.alt) {
            return Some(crate::win32_keys::enter(m.shift, m.control, m.alt));
        }
        // ConPTY combines a bare Escape with the next key as an Alt chord.
        if k.key == "escape" {
            return Some(crate::win32_keys::escape(m.shift, m.control, m.alt));
        }
    }
    // F3 has the form of the keys beside it, as today's apps send it; libghostty's is one more.
    let held = 1 + u8::from(m.shift) + 2 * u8::from(m.alt) + 4 * u8::from(m.control);
    if old && k.key == "f3" && held > 1 {
        return Some(format!("\x1b[1;{held}R").into_bytes());
    }
    let Some((key, shifted, unshifted)) = map_key(&k.key) else {
        return k.key_char.as_ref().map(|text| text.as_bytes().to_vec());
    };
    let mods = held_down(k, Modifiers { shift: m.shift || shifted, ..m });
    let text = match k.key.as_str() {
        "space" => Some(" ".to_owned()),
        _ => k.key_char.clone(),
    };
    // macOS translates Option into text unless it is configured as Alt.
    // That text can be ASCII too (Slovenian Shift-Option-2 -> "@").
    // Other platforms keep Alt shortcuts unless they produced non-ASCII text.
    let mut consumed = mods & GHOSTTY_MODS_SHIFT as GhosttyMods;
    let option_as_alt = {
        #[cfg(target_os = "macos")]
        { gpui_macos::option_as_alt().uses_alt(k.option_side) }
        #[cfg(not(target_os = "macos"))]
        { false }
    };
    if m.alt && !option_as_alt && text.as_deref().is_some_and(|t| !t.is_empty() && (cfg!(target_os = "macos") || !t.is_ascii())) {
        consumed |= GHOSTTY_MODS_ALT as GhosttyMods;
    }
    #[cfg(target_os = "macos")]
    {
        vt.option_as_alt = match gpui_macos::option_as_alt() {
            gpui_macos::OptionAsAlt::None => GHOSTTY_OPTION_AS_ALT_FALSE,
            gpui_macos::OptionAsAlt::Both => GHOSTTY_OPTION_AS_ALT_TRUE,
            gpui_macos::OptionAsAlt::Left => GHOSTTY_OPTION_AS_ALT_LEFT,
            gpui_macos::OptionAsAlt::Right => GHOSTTY_OPTION_AS_ALT_RIGHT,
        };
    }
    Some(vt.encode_key(action, key, mods, consumed, text.as_deref(), unshifted))
}

pub(super) fn control_alias_bytes(vt: &mut vt::Vt, key: GhosttyKey, text: &str, shifted: bool, legacy: Vec<u8>) -> Vec<u8> {
    // libghostty has no mode-2 getter. Probe with printable base text so its
    // encoder can preserve the chord when modifyOtherKeys requests CSI 27.
    let mods = GHOSTTY_MODS_CTRL as GhosttyMods | if shifted { GHOSTTY_MODS_SHIFT as GhosttyMods } else { 0 };
    let encoded = vt.encode_key(GHOSTTY_KEY_ACTION_PRESS, key, mods, 0, Some(text), text.chars().next());
    if encoded.starts_with(b"\x1b[27;") { encoded } else { legacy }
}

pub(super) const SHIFTED_KEYS: &[(char, char)] = &[
    ('~', '`'), ('!', '1'), ('@', '2'), ('#', '3'), ('$', '4'), ('%', '5'), ('^', '6'), ('&', '7'),
    ('*', '8'), ('(', '9'), (')', '0'), ('_', '-'), ('+', '='), ('{', '['), ('}', ']'), ('|', '\\'),
    (':', ';'), ('"', '\''), ('<', ','), ('>', '.'), ('?', '/'),
];

pub(super) fn map_key(key: &str) -> Option<(GhosttyKey, bool, Option<char>)> {
    let named = match key {
        "enter" => GHOSTTY_KEY_ENTER,
        "tab" => GHOSTTY_KEY_TAB,
        "escape" => GHOSTTY_KEY_ESCAPE,
        "backspace" => GHOSTTY_KEY_BACKSPACE,
        "space" => return Some((GHOSTTY_KEY_SPACE, false, Some(' '))),
        "delete" => GHOSTTY_KEY_DELETE,
        "insert" => GHOSTTY_KEY_INSERT,
        "home" => GHOSTTY_KEY_HOME,
        "end" => GHOSTTY_KEY_END,
        "pageup" => GHOSTTY_KEY_PAGE_UP,
        "pagedown" => GHOSTTY_KEY_PAGE_DOWN,
        "up" => GHOSTTY_KEY_ARROW_UP,
        "down" => GHOSTTY_KEY_ARROW_DOWN,
        "left" => GHOSTTY_KEY_ARROW_LEFT,
        "right" => GHOSTTY_KEY_ARROW_RIGHT,
        _ => GHOSTTY_KEY_UNIDENTIFIED,
    };
    if named != GHOSTTY_KEY_UNIDENTIFIED {
        return Some((named, false, None));
    }
    // C enums are int on Linux and unsigned on macOS, so offsets take the constants' own type.
    if let Some(n) = key.strip_prefix('f').and_then(|n| n.parse::<u8>().ok())
        && (1..=12).contains(&n)
    {
        return Some((GHOSTTY_KEY_F1 + (n - 1) as GhosttyKey, false, None));
    }
    let mut chars = key.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else { return None };
    let (base, shifted) = match SHIFTED_KEYS.iter().find(|(s, _)| *s == c) {
        Some((_, b)) => (*b, true),
        None => (c, false),
    };
    let code = match base {
        'a'..='z' => GHOSTTY_KEY_A + (base as u8 - b'a') as GhosttyKey,
        '0'..='9' => GHOSTTY_KEY_DIGIT_0 + (base as u8 - b'0') as GhosttyKey,
        '`' => GHOSTTY_KEY_BACKQUOTE,
        '\\' => GHOSTTY_KEY_BACKSLASH,
        '[' => GHOSTTY_KEY_BRACKET_LEFT,
        ']' => GHOSTTY_KEY_BRACKET_RIGHT,
        ',' => GHOSTTY_KEY_COMMA,
        '=' => GHOSTTY_KEY_EQUAL,
        '-' => GHOSTTY_KEY_MINUS,
        '.' => GHOSTTY_KEY_PERIOD,
        '\'' => GHOSTTY_KEY_QUOTE,
        ';' => GHOSTTY_KEY_SEMICOLON,
        '/' => GHOSTTY_KEY_SLASH,
        _ => GHOSTTY_KEY_UNIDENTIFIED,
    };
    Some((code, shifted, Some(base)))
}

/// OS text input (AltGr, Pinyin, Japanese, Korean, dead keys) types here.
/// Native composition previews reach this handler; other keys go through
/// `key_bytes`. The program gets the finished text as it is.
impl EntityInputHandler for TerminalView {
    fn text_for_range(&mut self, range: std::ops::Range<usize>, adjusted: &mut Option<std::ops::Range<usize>>, _w: &mut Window, _cx: &mut Context<Self>) -> Option<String> {
        let marked = self.grid.borrow().marked.clone().unwrap_or_default();
        let units: Vec<u16> = marked.encode_utf16().collect();
        let range = range.start.min(units.len())..range.end.min(units.len());
        *adjusted = Some(range.clone());
        Some(String::from_utf16_lossy(&units[range]))
    }

    fn selected_text_range(&mut self, _ignore_disabled: bool, _w: &mut Window, _cx: &mut Context<Self>) -> Option<UTF16Selection> {
        let len = self.grid.borrow().marked.as_ref().map_or(0, |m| m.encode_utf16().count());
        Some(UTF16Selection { range: len..len, reversed: false })
    }

    fn marked_text_range(&self, _w: &mut Window, _cx: &mut Context<Self>) -> Option<std::ops::Range<usize>> {
        self.grid.borrow().marked.as_ref().filter(|m| !m.is_empty()).map(|m| 0..m.encode_utf16().count())
    }

    fn unmark_text(&mut self, _w: &mut Window, cx: &mut Context<Self>) {
        self.grid.borrow_mut().marked = None;
        cx.notify();
    }

    fn replace_text_in_range(&mut self, _range: Option<std::ops::Range<usize>>, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.grid.borrow_mut().marked = None;
        // While the find field holds the keys, the input-method path must not
        // be a way around that (see `key_down`); with the terminal focused,
        // input methods type into the program as usual.
        if !self.find_field_focused(window, cx) {
            self.send(text.as_bytes());
        }
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _range: Option<std::ops::Range<usize>>,
        text: &str,
        _selected: Option<std::ops::Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Composition previews stay out of the terminal too while the find
        // field holds the keys; with the terminal focused they show as usual.
        if self.find_field_focused(window, cx) {
            return;
        }
        self.grid.borrow_mut().marked = (!text.is_empty()).then(|| text.to_owned());
        cx.notify();
    }

    fn bounds_for_range(&mut self, range: std::ops::Range<usize>, _element: Bounds<Pixels>, _w: &mut Window, _cx: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let g = self.grid.borrow();
        let at = g.cursor_at?;
        Some(Bounds::new(at.origin + point(g.cell.width * range.start as f32, px(0.0)), at.size))
    }

    fn character_index_for_point(&mut self, _point: Point<Pixels>, _w: &mut Window, _cx: &mut Context<Self>) -> Option<usize> {
        None
    }
}

impl TerminalView {
    pub(super) fn key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.find_field_focused(window, cx) {
            // The field's keys never reach the program.
            if ev.keystroke.key == "escape" {
                self.close_search(window, cx);
                cx.stop_propagation();
            }
            return;
        }
        // As with SwiftTerm the menus and the Mac itself come first (Command+` goes to the next window); what they leave comes again.
        #[cfg(target_os = "macos")]
        if ev.keystroke.modifiers.platform && gpui_macos::leave_to_system() {
            return;
        }
        if self.send_key_event(ev, cx) {
            cx.stop_propagation();
        }
    }

    /// A program that asked for it (the kitty protocol's event types) hears of a key going up too, when it heard of it going down.
    pub(super) fn key_up(&mut self, ev: &KeyUpEvent, _: &mut Window, _: &mut Context<Self>) {
        let pressed = self.pressed.iter().position(|k| *k == ev.keystroke.key).map(|i| self.pressed.swap_remove(i));
        let mut g = self.grid.borrow_mut();
        if pressed.is_some() && g.vt.reports_releases() {
            let bytes = encoded(&mut g.vt, &ev.keystroke, GHOSTTY_KEY_ACTION_RELEASE);
            drop(g);
            self.send(&bytes.unwrap_or_default());
        }
    }

    /// The page keys turn a page of the history: on the Mac by themselves, unless the program asked for them (its cursor keys are an
    /// application's, or it speaks the kitty protocol), on Windows with Shift.
    fn page_key(&self, k: &Keystroke) -> Option<ScrollTarget> {
        let m = k.modifiers;
        let vt = &self.grid.borrow().vt;
        let ours = if cfg!(windows) { m.shift } else { !m.shift && !m.control && !m.platform && vt.kitty_keyboard_flags() == 0 && !vt.application_cursor() };
        match k.key.as_str() {
            "pageup" if ours => Some(ScrollTarget::Pages(-1.0)),
            "pagedown" if ours => Some(ScrollTarget::Pages(1.0)),
            _ => None,
        }
    }

    pub(super) fn send_key_event(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let k = &ev.keystroke;
        let m = k.modifiers;
        // Windows: Ctrl+C with a selection copies it and ends it (without one it interrupts), Ctrl+V and Shift+Insert paste.
        if cfg!(windows) && !m.alt && !m.platform {
            if m.control && !m.shift && k.key == "c" && self.selection().is_some() && self.copy(cx) {
                self.clear_selection(cx);
                return true;
            }
            if (m.control && !m.shift && k.key == "v") || (m.shift && !m.control && k.key == "insert") {
                self.paste(cx);
                cx.emit(TerminalEvent::Typed);
                return true;
            }
        }
        // Typing clears a selection, as in Herdr.
        if !k.key.starts_with("shift") && !k.key.starts_with("control") && !k.key.starts_with("alt") {
            self.clear_selection(cx);
        }
        if let Some(page) = self.page_key(k) {
            self.scroll_history(page, cx);
            return true;
        }
        // The AI's prompt gets the editing keys the Mac sends it: Shift+Enter a new line, Ctrl+Backspace a word back, Ctrl+Delete a
        // word ahead. Only an AI: ConPTY hands a shell ESC CR as Alt+Enter, and reads the other two by itself.
        let edit: Option<&[u8]> = match (k.key.as_str(), m.shift, m.control) {
            ("enter", true, false) => Some(b"\x1b\r"),
            ("backspace", false, true) => Some(b"\x1b\x7f"),
            ("delete", false, true) => Some(b"\x1bd"),
            _ => None,
        };
        let edit = edit.filter(|_| cfg!(windows) && !m.alt && !m.platform && self.ai_front());
        let bytes = edit.map(<[u8]>::to_vec).or_else(|| key_bytes(&mut self.grid.borrow_mut().vt, ev));
        if let Some(bytes) = bytes {
            // With Option it was text or an editing key, not a key of its own.
            if self.grid.borrow().vt.reports_releases() && (!m.alt || bytes.starts_with(b"\x1b[")) && !self.pressed.contains(&k.key) {
                self.pressed.push(k.key.clone());
            }
            self.send(&bytes);
            cx.emit(TerminalEvent::Typed);
            return true;
        }
        false
    }
}

//! What goes between the terminal and the clipboard: text, files, pictures, and what an AI has selected itself.
use super::*;

/// Claude's own key for copying what is selected in its view: Ctrl+Shift+C in the kitty keyboard protocol.
const COPY_KEY: &[u8] = b"\x1b[99;6u";

/// A live macOS screenshot thumbnail, dropped before it saved.
///
/// macOS writes such an image into a private `NSIRD_*` directory under
/// `TemporaryItems` and grants read access to it only to the app that received
/// the drop, and only until the thumbnail saves.
pub(super) fn is_temporary_screenshot(path: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    path.ancestors().skip(1).any(|directory| {
        directory
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("NSIRD_"))
            && directory
                .parent()
                .and_then(Path::file_name)
                .is_some_and(|name| name == "TemporaryItems")
    })
}

/// Whether these bytes are an image the pane can open.
pub(super) fn is_image_bytes(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.starts_with(&[0xff, 0xd8, 0xff])
}

/// Copies a live screenshot thumbnail somewhere what runs in the terminal can
/// read it, and says where.
///
/// macOS gives read access to the thumbnail's temporary file only to the app
/// that received the drop, and the file is gone within seconds. This app can
/// read it now, so it copies the bytes into the temp directory and the path
/// that is typed stays readable.
fn stage_temporary_screenshot(path: &Path) -> Option<PathBuf> {
    let bytes = std::fs::read(path).ok()?;
    if !is_image_bytes(&bytes) {
        return None;
    }
    let directory = std::env::temp_dir().join("orbiterm-drops");
    std::fs::create_dir_all(&directory).ok()?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_millis();
    let name = path.file_name()?.to_str()?;
    let staged = directory.join(format!("{stamp}-{name}"));
    std::fs::write(&staged, &bytes).ok()?;
    Some(staged)
}

/// Files on the clipboard: their text is only the bare path, which an agent
/// reads as words, not as an image to attach.
pub(super) fn copied_files(item: &ClipboardItem) -> Option<Vec<std::path::PathBuf>> {
    item.entries().iter().find_map(|e| match e {
        ClipboardEntry::ExternalPaths(p) if !p.paths().is_empty() => Some(p.paths().to_vec()),
        _ => None,
    })
}

/// Paths as the shell reads them, with a trailing space, never Enter. None when one can't be pasted safely: a newline becomes
/// Enter in an unbracketed paste. The Mac puts a backslash before what a shell reads (as iTerm2 does); on Windows such a path
/// goes in double quotes, which PowerShell, cmd and Claude's prompt all take.
pub(super) fn quote_paths(paths: &[PathBuf]) -> Option<String> {
    let special = |c: char| if cfg!(windows) { c.is_whitespace() || "&()[]{}^=;!'+,`$@#%".contains(c) } else { " \\'\"`$!&|;<>()[]{}*?#~^=".contains(c) };
    let mut out = String::new();
    for path in paths {
        let p = path.to_str()?;
        if p.is_empty() || p.chars().any(char::is_control) {
            return None;
        }
        if !p.contains(special) {
            out.push_str(p);
        } else if cfg!(windows) {
            out.push_str(&format!("\"{p}\""));
        } else {
            for c in p.chars() {
                if special(c) {
                    out.push('\\');
                }
                out.push(c);
            }
        }
        out.push(' ');
    }
    (!out.is_empty()).then_some(out)
}

pub(super) fn paste_image_fallback(vt: &mut vt::Vt, text: Option<&str>) -> Option<Vec<u8>> {
    // Windows console programs expect the terminal to paste clipboard text.
    if cfg!(windows) && let Some(text) = text {
        return Some(vt.paste_bytes(text));
    }
    let keystroke = Keystroke::parse("ctrl-v").ok()?;
    encoded(vt, &keystroke, GHOSTTY_KEY_ACTION_PRESS)
}

impl TerminalView {
    /// Text as a paste: bracketed when the program asked for it.
    pub fn paste_text(&self, text: &str) {
        let bytes = self.grid.borrow().vt.paste_bytes(text);
        self.send(&bytes);
    }

    /// Files dropped on the terminal: their paths typed in, quoted, as a paste (the AIs read a dropped image that way).
    pub fn paste_paths(&self, paths: &[PathBuf], cx: &mut Context<Self>) {
        let [path] = paths else { return self.type_paths(paths) };
        if !is_temporary_screenshot(path) {
            return self.type_paths(paths);
        }
        let path = path.clone();
        cx.spawn(async move |this, cx| {
            let there = path.clone();
            let staged = cx.background_spawn(async move { stage_temporary_screenshot(&there) }).await;
            let _ = this.update(cx, |t, _| t.type_paths(&[staged.unwrap_or(path)]));
        })
        .detach();
    }

    fn type_paths(&self, paths: &[PathBuf]) {
        if let Some(text) = quote_paths(paths) {
            self.paste_text(&text);
        }
    }

    /// Text as a paste; copied files (Finder, a clipboard manager's image) as if dropped; an image alone (a screenshot) as
    /// Ctrl+V while an AI is in front, its key for taking it off the clipboard.
    pub fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else { return };
        if let Some(paths) = copied_files(&item) {
            self.paste_paths(&paths, cx);
        } else if let Some(text) = item.text() {
            self.paste_text(&text);
        } else if item.entries().iter().any(|e| matches!(e, ClipboardEntry::Image(_))) && self.ai_front() {
            self.paste_image(cx);
        }
    }

    /// Ctrl+V: clipboard text on Windows, or the key itself (a program reads the clipboard's image on its own).
    pub fn paste_image(&mut self, cx: &mut Context<Self>) {
        let text = if cfg!(windows) { cx.read_from_clipboard().and_then(|c| c.text()) } else { None };
        let bytes = paste_image_fallback(&mut self.grid.borrow_mut().vt, text.as_deref());
        if let Some(bytes) = bytes {
            self.send(&bytes);
        }
    }

    /// Copies the selection to the clipboard .
    /// Returns whether anything was copied. Does not clear the selection: mouse
    /// copy-on-select uses this and keeps the highlight.
    pub fn copy(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(text) = self.grid.borrow().vt.selection_text() else {
            return false;
        };
        self.asked.take();
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        cx.emit(TerminalEvent::Copied(text));
        true
    }

    /// Copy with nothing selected here while an AI is in front: the selection is the AI's (a drag goes to it). Claude is asked to copy
    /// it with its own key; it answers with OSC 52, which lands on the clipboard. To Codex and Cursor that key is Ctrl+C, which quits
    /// them: no other AI gets it. What it copied by itself is copied again, else the clipboard stays as it is. False: no AI is here, or
    /// something is selected.
    pub fn copy_ai_selection(&mut self, cx: &mut Context<Self>) -> bool {
        if self.selected_text().is_some() || !(self.ai_front() || cfg!(windows) && self.ai) {
            return false;
        }
        if self.claude_front() {
            // Windows asks only a full-screen view that follows the mouse: without one the key would be taken as text.
            if !cfg!(windows) || self.ai_view() {
                self.send(COPY_KEY);
            }
        } else if let Some(text) = self.copied_by_ai() {
            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
            cx.emit(TerminalEvent::Copied(text));
        }
        true
    }

    /// Whether something may be selected in the AI's own view: only one that follows the mouse selects.
    pub fn picked(&self) -> bool {
        self.picked.is_some() && self.ai_view()
    }

    /// Nothing is selected there any more.
    pub fn drop_picked(&mut self) {
        self.picked = None;
    }

    /// The AI copied this by itself for what was selected at `at`.
    pub fn picked_text(&mut self, at: f64, text: String) {
        if let Some(picked) = self.picked.as_mut().filter(|p| p.at == at) {
            picked.text = Some(text);
        }
    }

    /// What the AI in front copied by itself as a selection in its view ended, until something is typed.
    pub fn copied_by_ai(&self) -> Option<String> {
        let typed = self.grid.borrow().session.typed_at();
        self.picked.as_ref().filter(|p| typed <= p.at)?.text.clone()
    }

    /// Asks Claude for what is selected in its view with its copy key. Its answer comes here, not onto the clipboard.
    pub fn ask_selection(&mut self) -> async_channel::Receiver<String> {
        let (answer, answers) = async_channel::bounded(1);
        // What is sent ends a question: this one begins after.
        self.send(COPY_KEY);
        self.asked.replace(Some(answer));
        answers
    }

    /// What the screen shows, without the ends of its lines.
    pub fn screen_text(&self) -> String {
        let g = self.grid.borrow();
        (0..g.vt.rows).filter_map(|y| g.vt.viewport_row(y)).flatten().map(|c| c.text).collect()
    }
}

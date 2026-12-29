//! The mouse: what the program gets of it, and the link under it.
use super::*;

// Held-button events belong to the pane that received the press.
pub(super) fn track_mouse_button(buttons: &mut Vec<MouseButton>, action: GhosttyMouseAction, button: Option<MouseButton>) -> bool {
    if let Some(button) = button {
        if action == GHOSTTY_MOUSE_ACTION_PRESS {
            if !buttons.contains(&button) {
                buttons.push(button);
            }
        } else if !buttons.contains(&button) {
            return false;
        } else if action == GHOSTTY_MOUSE_ACTION_RELEASE {
            buttons.retain(|b| *b != button);
        }
    }
    true
}

/// Shift (and on the Mac Option or Command, as in iTerm2) with the mouse keeps it the terminal's: selecting, the menu.
pub(super) fn keeps_mouse(m: Modifiers) -> bool {
    m.shift || (cfg!(target_os = "macos") && (m.alt || m.platform))
}

pub(super) fn mouse_mods(m: Modifiers) -> GhosttyMods {
    let mut mods = 0;
    if m.shift {
        mods |= GHOSTTY_MODS_SHIFT as GhosttyMods;
    }
    if m.alt {
        mods |= GHOSTTY_MODS_ALT as GhosttyMods;
    }
    if m.control {
        mods |= GHOSTTY_MODS_CTRL as GhosttyMods;
    }
    mods
}

/// The one-line note under the pointer over a path.
pub(super) struct Hint(pub(super) SharedString);

impl Render for Hint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(10.0))
            .py(px(5.0))
            .rounded(px(5.0))
            .border_1()
            .border_color(crate::settings::color("border"))
            .bg(crate::settings::color("popover"))
            .text_color(crate::settings::color("foreground"))
            .text_size(px(12.0))
            .child(self.0.clone())
    }
}

pub(super) fn link_mods(m: &Modifiers) -> bool {
    let key = if cfg!(target_os = "macos") { m.platform && !m.control } else { m.control && !m.platform };
    key && !m.alt && !m.shift
}

pub(super) fn local(g: &Grid, p: Point<Pixels>) -> (f32, f32) {
    (f32::from(p.x - g.origin.x).max(0.0), f32::from(p.y - g.origin.y).max(0.0))
}

/// A pointer position and the grid for mouse reports, in device pixels
/// (SGR-pixels mode reports pixels, as in Ghostty).
pub(super) fn mouse_at(g: &Grid, p: Point<Pixels>) -> ((f32, f32), (u32, u32, f32, f32)) {
    let ((x, y), s) = (local(g, p), g.scale);
    ((x * s, y * s), (g.vt.cols as u32, g.vt.rows as u32, f32::from(g.cell.width) * s, f32::from(g.cell.height) * s))
}

impl TerminalView {
    /// The program tracks the mouse and Shift isn't held (Shift keeps the mouse the terminal's).
    pub(super) fn takes_mouse(&self, mods: Modifiers) -> bool {
        self.grid.borrow().vt.mouse_tracking() && !keeps_mouse(mods) && (!cfg!(target_os = "macos") || self.ai_front())
    }

    /// The Mac hands the mouse to an AI's program only, from the press that began a gesture to its release, as main's terminal does:
    /// any other program that asks for it gets the terminal's own selection. Windows hands it to any program that asks.
    pub(super) fn mouse_for_program(&self, action: GhosttyMouseAction) -> bool {
        if !cfg!(target_os = "macos") {
            return true;
        }
        let first = self.grid.borrow().buttons_down.is_empty();
        if action != GHOSTTY_MOUSE_ACTION_PRESS {
            return !first && self.ai_mouse.get();
        }
        if first {
            self.ai_mouse.set(self.ai_front());
        }
        self.ai_mouse.get()
    }

    /// Sends a mouse event to a program that tracks the mouse. Returns whether it did
    /// (shift keeps the mouse for the app: selecting, the menu).
    pub(super) fn mouse(&mut self, action: GhosttyMouseAction, button: Option<MouseButton>, pos: Point<Pixels>, mods: Modifiers) -> bool {
        // The Mac's middle button is the shortcut wheel's, never the program's.
        if (cfg!(target_os = "macos") && button == Some(MouseButton::Middle)) || !self.mouse_for_program(action) {
            return false;
        }
        let mut g = self.grid.borrow_mut();
        if !track_mouse_button(&mut g.buttons_down, action, button) {
            return false;
        }
        if !g.vt.mouse_tracking() || keeps_mouse(mods) {
            return false;
        }
        let b = button.map(|b| match b {
            MouseButton::Left => GHOSTTY_MOUSE_BUTTON_LEFT,
            MouseButton::Right => GHOSTTY_MOUSE_BUTTON_RIGHT,
            MouseButton::Middle => GHOSTTY_MOUSE_BUTTON_MIDDLE,
            _ => GHOSTTY_MOUSE_BUTTON_UNKNOWN,
        });
        let ((mut x, y), size) = mouse_at(&g, pos);
        // The program reports cells as it laid them out, not as they show reordered.
        if crate::settings::get().terminal_rtl
            && let Some(cells) = g.vt.viewport_row((y / size.3) as u16)
        {
            x = bidi_shift_x(&cells, x, size.2, false);
        }
        let any = !g.buttons_down.is_empty();
        let bytes = g.vt.encode_mouse(action, b, mouse_mods(mods), x, y, size, any);
        // Unpressed pointer motion keeps the normal output pacing.
        self.send_pointer_input(&g, &bytes, action != GHOSTTY_MOUSE_ACTION_MOTION || button.is_some());
        true
    }

    /// The link at a window position, where it shows, and the text it was found as.
    pub(super) fn link_at(&self, pos: Point<Pixels>) -> Option<(links::Target, vt::Spans, String)> {
        let g = self.grid.borrow();
        let (x, y) = local(&g, pos);
        let (mut col, row) = ((x / f32::from(g.cell.width)) as u16, (y / f32::from(g.cell.height)) as u16);
        // The link is in logical columns, the pointer in visual ones.
        if crate::settings::get().terminal_rtl
            && let Some(cells) = g.vt.viewport_row(row)
            && let Some(visual) = bidi_row(&cells)
            && let Some(&logical) = visual.map.get(col as usize)
        {
            col = logical as u16;
        }
        // A relative path is one from the folder the terminal is in now; on the Mac from the one it started in.
        let cwd = if cfg!(windows) { g.session.current_dir() } else { g.session.cwd() };
        let cwd = Some(cwd.as_path());
        let mut target = None;
        let mut found = String::new();
        use vt::LinkScan;
        let hit = g.vt.link_at(col, row, |text, at, scan| {
            let range = links::find(text, at)?;
            let link = links::resolve(&text[range.clone()], cwd)?;
            let eligible = match scan {
                LinkScan::Plain => true,
                LinkScan::Joined => matches!(link, links::Target::File(_)),
                LinkScan::Unresolved => false,
            };
            eligible.then(|| target = Some(link))?;
            found = text[range.clone()].to_owned();
            Some(range)
        })?;
        // OSC 8 bypasses text detection: the URI is already the full destination.
        let target = target.or_else(|| links::resolve(&hit.target, cwd))?;
        if found.is_empty() {
            found = hit.target;
        }
        Some((target, hit.spans, found))
    }

    pub(super) fn click_link(&mut self, pos: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        match self.link_at(pos) {
            Some((links::Target::File(path), _, text)) if path.is_file() => {
                let (line, column) = links::position(&text, &path);
                cx.emit(TerminalEvent::OpenFile { path, line, column });
            }
            // Which of these may open, and whether to ask first, is for the app (it has a window to ask in).
            Some((target, ..)) => cx.emit(TerminalEvent::OpenLink(target)),
            None => return false,
        }
        true
    }
}

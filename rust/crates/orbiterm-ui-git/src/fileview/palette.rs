//! The command palette and the commands it runs.
use super::*;

impl FileView {
    /// The commands this editor has, with their keys (VS Code's, as they are on this system).
    pub(super) fn commands(&self) -> Vec<Command> {
        let mac = cfg!(target_os = "macos");
        let k = |mac_keys: &[&str], win: &[&str]| (if mac { mac_keys } else { win }).iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
        let mut all = vec![
            ("find", k(&["\u{2318}", "F"], &["Ctrl", "F"])),
            ("replace", k(&["\u{2325}", "\u{2318}", "F"], &["Ctrl", "H"])),
            ("goto", k(&["\u{2303}", "G"], &["Ctrl", "G"])),
            ("problem-next", k(&["F8"], &["F8"])),
            ("problem-back", k(&["\u{21e7}", "F8"], &["Shift", "F8"])),
            ("comment", k(&["\u{2318}", "/"], &["Ctrl", "/"])),
            ("line-up", k(&["\u{2325}", "\u{2191}"], &["Alt", "Up"])),
            ("line-down", k(&["\u{2325}", "\u{2193}"], &["Alt", "Down"])),
            ("line-delete", k(&["\u{21e7}", "\u{2318}", "K"], &["Ctrl", "Shift", "K"])),
            ("line-below", k(&["\u{2318}", "\u{21a9}"], &["Ctrl", "Enter"])),
            ("select-all", k(&["\u{2318}", "A"], &["Ctrl", "A"])),
            ("undo", k(&["\u{2318}", "Z"], &["Ctrl", "Z"])),
            ("redo", k(&["\u{21e7}", "\u{2318}", "Z"], &["Ctrl", "Y"])),
            ("suggest", k(&["\u{2303}", "Space"], &["Ctrl", "Space"])),
            ("save", k(&["\u{2318}", "S"], &["Ctrl", "S"])),
        ];
        if self.lang.is_some_and(|l| l.id == "markdown") {
            all.push(("preview", k(&["\u{21e7}", "\u{2318}", "V"], &["Ctrl", "Shift", "V"])));
        }
        all.into_iter().map(|(id, keys)| Command { id, label: t(&format!("editor.cmd.{id}")), keys }).collect()
    }

    pub(super) fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sug = None;
        self.tools.update(cx, |t, cx| t.shut_goto(cx));
        let all = self.commands();
        let palette = cx.new(|cx| Palette::new(all, self.state.clone(), window, cx));
        let sub = cx.subscribe_in(&palette, window, |this, palette, event: &PaletteEvent, window, cx| {
            this.palette = None;
            // Shut because the user went elsewhere (another tab, another field): the keyboard stays there.
            if matches!(event, PaletteEvent::Run(_)) || palette.focus_handle(cx).is_focused(window) {
                this.state.update(cx, |s, cx| s.focus(window, cx));
            }
            if let PaletteEvent::Run(id) = event {
                this.command(id, window, cx);
            }
            cx.notify();
        });
        self.palette = Some((palette, sub));
        cx.notify();
    }

    pub(super) fn command(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let tools = self.tools.clone();
        let lines = |op: LineOp, window: &mut Window, cx: &mut Context<Self>| tools.update(cx, |t, cx| t.lines(op, window, cx));
        match id {
            "find" => tools.update(cx, |t, cx| t.open_find(false, window, cx)),
            "replace" => tools.update(cx, |t, cx| t.open_find(true, window, cx)),
            "goto" => tools.update(cx, |t, cx| t.open_goto(window, cx)),
            "problem-next" => self.next_problem(false, window, cx),
            "problem-back" => self.next_problem(true, window, cx),
            "comment" => lines(LineOp::Comment, window, cx),
            "line-up" => lines(LineOp::Up, window, cx),
            "line-down" => lines(LineOp::Down, window, cx),
            "line-delete" => lines(LineOp::Delete, window, cx),
            "line-below" => lines(LineOp::Below, window, cx),
            "select-all" => self.state.update(cx, |s, cx| s.select_all(window, cx)),
            "undo" => window.dispatch_action(Undo.boxed_clone(), cx),
            "redo" => window.dispatch_action(Redo.boxed_clone(), cx),
            "suggest" => self.suggest_now(cx),
            "save" => self.with(window, cx, |e, id| e.save_key(id)),
            "preview" => self.toggle_mode(window, cx),
            _ => {}
        }
    }
}

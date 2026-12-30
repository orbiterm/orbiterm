//! The env file as text (env-editor.js, EnvTextEditor): VS Code's editor in the terminals' font, with its dotenv colours, its
//! find bar and its keys (the kit's `code`). A copy is marked as a secret; while the streamer mode hides values the text is the masked one, is only
//! read, and nothing of it is copied.

mod highlight;

use highlight::*;
use crate::clipboard;
use crate::kit::r;
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{
    Copy, Cut, Editor as TextView, EditorState as TextState, FoldRange, HighlightStyleResolver, InputAccessibility, InputEdit, InputEvent, InputHighlighter, Paste, Position, Rope, RopeExt,
};
use orbiterm_base::t;
use orbiterm_ui::c;
use orbiterm_ui::code::{self, Tools};
use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;

pub enum PaneEvent {
    Typed,
    /// Something was put on the clipboard.
    Copied,
    /// The cursor is somewhere else.
    Moved,
}

/// One document in the field. Another file, or the masked text, is another one of these: an undo never brings one's text into
/// the other.
pub struct TextPane {
    state: Entity<TextState>,
    masked: bool,
    /// The find bar, the minimap, the marks of what the cursor is on, the keys for whole lines.
    tools: Entity<Tools>,
    /// There may be more than one cursor.
    many: bool,
    /// Whole lines were copied with nothing selected (a mark of the text, never the text): they are pasted above the cursor's line.
    lines: Option<u64>,
    at: Position,
    doc: Rc<RefCell<Doc>>,
    _subs: [Subscription; 2],
}

impl EventEmitter<PaneEvent> for TextPane {}

impl Focusable for TextPane {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.state.focus_handle(cx)
    }
}

impl TextPane {
    pub fn new(text: String, masked: bool, editable: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = cx.new(|cx| {
            TextState::new(window, cx).line_number(true).folding(false).soft_wrap(false).searchable(false).auto_close(false).smart_indent(false).context_menu(false).language("plaintext")
        });
        let doc = Rc::new(RefCell::new(Doc::default()));
        state.update(cx, |s, cx| {
            s.set_editor_style(code::style(false));
            let shared = doc.clone();
            s.set_highlighter_factory(Rc::new(move |_| Some(Box::new(Dotenv { doc: shared.clone() }) as Box<dyn InputHighlighter>)), cx);
            s.set_accessibility(InputAccessibility::new(Some(Role::MultilineTextInput)).with_label(Some(t("env.text.a11y").into())));
            s.set_value(text, window, cx);
            s.set_readonly(!editable, cx);
        });
        let tools = cx.new(|cx| {
            let mut tools = Tools::new(state.clone(), window, cx);
            (tools.comment, tools.wraps) = (Some("#"), false);
            let doc = doc.clone();
            tools.brackets = Some(Rc::new(move |row| doc.try_borrow().map(|d| d.brackets(row)).unwrap_or_default()));
            tools
        });
        let subs = [
            cx.subscribe(&state, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.emit(PaneEvent::Typed);
                }
            }),
            cx.observe(&state, |this: &mut Self, state, cx| {
                let at = state.read(cx).cursor_position();
                if at != this.at {
                    this.at = at;
                    cx.emit(PaneEvent::Moved);
                }
                cx.notify();
            }),
        ];
        TextPane {
            state,
            masked,
            tools,
            many: false,
            lines: None,
            at: Position::default(),
            doc,
            _subs: subs,
        }
    }

    /// The minimap's lines in their colours, and what changes with those.
    fn cells(&self) -> (u64, code::Cells) {
        let fg = c("code-fg");
        let doc = self.doc.clone();
        let cells: code::Cells = Rc::new(move |row| {
            let Ok(doc) = doc.try_borrow() else { return Default::default() };
            let mut line = doc.text.slice_line(row).to_string();
            line.truncate(line.trim_end_matches(['\n', '\r']).len());
            let (colors, _) = line_colors(&line);
            let mut runs: Vec<(Range<usize>, Hsla)> = vec![];
            for (i, token) in colors.iter().enumerate() {
                if token.is_empty() {
                    continue;
                }
                match runs.last_mut() {
                    Some((r, _)) if r.end == i && colors[i - 1] == *token => r.end = i + 1,
                    _ => runs.push((i..i + 1, c(token))),
                }
            }
            (line, runs)
        });
        ((u64::from(c("a1").h.to_bits()) << 20) ^ (u64::from(fg.l.to_bits()) << 40), cells)
    }

    pub fn text(&self, cx: &App) -> String {
        self.state.read(cx).text().to_string()
    }

    /// The cursor's line and column, from 1.
    pub fn place(&self) -> (u32, u32) {
        (self.at.line + 1, self.at.character + 1)
    }

    pub fn set_editable(&mut self, on: bool, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| {
            if s.presentation().is_readonly() == on {
                s.set_readonly(!on, cx);
            }
        });
    }

    /// The file has other words now: only the part that differs is put in, as one step to undo, with the cursor and the place on
    /// the screen left where they are.
    pub fn set_text(&mut self, new: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !code::put_text(&self.state, new, window, cx) {
            return;
        }
        self.many = false;
        cx.notify();
    }

    /// To a line (from 1), in the middle of the view, with the keyboard.
    pub fn reveal(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        let line = (line.saturating_sub(1)).min(self.state.read(cx).text().lines_len().saturating_sub(1)) as u32;
        self.tools.update(cx, |t, cx| t.go_to(line, 0, window, cx));
        self.state.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    fn writing(&self, window: &Window, cx: &App) -> bool {
        self.state.read(cx).presentation().focus_handle().is_focused(window)
    }

    /// The keys, before the app's own. True: taken.
    pub fn key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.tools.update(cx, |t, cx| t.key(k, window, cx)) {
            self.many |= k.key == "d";
            return true;
        }
        if !self.writing(window, cx) {
            return false;
        }
        let m = &k.modifiers;
        match k.key.as_str() {
            "escape" if !m.control && !m.platform && !m.alt => {
                self.many = false;
                return false;
            }
            // The editor has the keyboard: what it has a key for goes to it, not to the app's menu.
            _ if m.platform || m.alt || m.control => {
                let own = cx.all_bindings_for_input(std::slice::from_ref(k)).iter().rev().find(|b| b.action().name().starts_with("input::")).map(|b| b.action().boxed_clone());
                let Some(own) = own else { return false };
                self.many |= own.name().contains("AddCursor");
                window.dispatch_action(own, cx);
            }
            _ => return false,
        }
        true
    }

    // ---------- the clipboard ----------

    /// Copy and cut. True: done here; else the field does it itself.
    fn clip(&mut self, cut: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.masked {
            return true;
        }
        let state = self.state.read(cx);
        let sel = state.selected_range();
        if self.many && state.is_copyable() {
            // Only the field knows where all its cursors are: its own copy is marked right after it.
            self.lines = None;
            cx.defer_in(window, |_, _, cx| {
                if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    clipboard::copy(&text, cx);
                    cx.emit(PaneEvent::Copied);
                }
            });
            return false;
        }
        let text = state.text();
        let (out, gone) = if sel.is_empty() {
            let row = text.offset_to_point(sel.start).row;
            (format!("{}\n", text.slice(text.line_start_offset(row)..text.line_end_offset(row))), code::whole_lines(text, row, row))
        } else {
            (text.slice(sel.clone()).to_string(), sel.clone())
        };
        let editable = !state.presentation().is_readonly();
        self.lines = sel.is_empty().then(|| mark(&out));
        clipboard::copy(&out, cx);
        cx.emit(PaneEvent::Copied);
        if cut && editable {
            self.state.update(cx, |s, cx| {
                s.set_selected_range(gone, cx);
                s.replace("", window, cx);
            });
        }
        true
    }

    /// Whole lines go above the cursor's line, and a paste brings the editor's own line ends. True: done here.
    fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.many || self.state.read(cx).presentation().is_readonly() {
            return false;
        }
        let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) else { return false };
        let plain = text.replace("\r\n", "\n").replace('\r', "\n");
        let above = self.lines == Some(mark(&plain)) && self.state.read(cx).selected_range().is_empty();
        if !above && plain == text {
            return false;
        }
        self.state.update(cx, |s, cx| {
            let at = s.selected_range();
            if above {
                let from = s.text().line_start_offset(s.text().offset_to_point(at.start).row);
                s.set_selected_range(from..from, cx);
            }
            let len = plain.len();
            s.replace(plain, window, cx);
            if above {
                s.set_selected_range(at.start + len..at.start + len, cx);
            }
        });
        true
    }
}

fn mark(text: &str) -> u64 {
    let mut h = DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

impl Render for TextPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = orbiterm_term::settings::get().font_size;
        let line_h = code::line_height(size);
        let focused = window.is_window_active() && self.writing(window, cx);
        self.state.update(cx, |s, _| s.set_editor_style(code::style(focused)));
        let (key, cells) = self.cells();
        self.tools.update(cx, |t, cx| t.prepare(code::Frame { font: orbiterm_term::settings::terminal_font().into(), size, line_h, scale: 1.0, top: 0.0, cells, key }, window, cx));
        div()
            .id("env-text")
            .relative()
            .size_full()
            .overflow_hidden()
            .font_family(orbiterm_term::settings::terminal_font())
            .text_size(px(size))
            .line_height(px(line_h))
            .text_color(c("a8"))
            .child(self.tools.read(cx).under(cx))
            .child(
                div()
                    .size_full()
                    .pt(r(0.25))
                    .capture_any_mouse_down(cx.listener(|this, ev: &MouseDownEvent, _, _| this.many = ev.modifiers.alt || (this.many && ev.modifiers.shift)))
                    .capture_action(cx.listener(|this, _: &Copy, window, cx| {
                        if this.clip(false, window, cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .capture_action(cx.listener(|this, _: &Cut, window, cx| {
                        if this.clip(true, window, cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .capture_action(cx.listener(|this, _: &Paste, window, cx| {
                        if this.paste(window, cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .child(TextView::new(&self.state)),
            )
            .child(self.tools.clone())
    }
}

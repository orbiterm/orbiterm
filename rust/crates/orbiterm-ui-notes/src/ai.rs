//! The AI popover: whether AIs may read or edit the notes, and which tools have the notes' server.

use crate::{c, em};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::t;
use orbiterm_notes::ai::{self, Mode};
use orbiterm_ui::controls::{button, segments, Look};

pub struct AiSheet {
    focus: FocusHandle,
    note: String,
}

impl Focusable for AiSheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// Opens the sheet; `note` may be empty (the board's chip).
pub fn open(note: &str, window: &mut Window, cx: &mut App) {
    let note = note.to_owned();
    let view = cx.new(|cx| AiSheet { focus: cx.focus_handle(), note });
    orbiterm_ui::layer::sheet(view, window, cx);
}

impl Render for AiSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = ai::mode();
        let modes = [(Mode::Off, t("notes.ai.chip.off").into()), (Mode::Read, t("notes.ai.seg.read").into()), (Mode::Write, t("notes.ai.seg.write").into())];
        let tools: Vec<String> = ai::TOOLS.iter().copied().filter(|t| t.present()).map(|t| format!("{} {}", t.name(), if t.registered("orbiterm-notes").is_some() { "✓" } else { "·" })).collect();
        let hidden = state_hidden(cx);
        let last = (!self.note.is_empty()).then(|| orbiterm_base::tp("notes.ai.hidden_count", &[("count", &hidden.to_string())]));
        orbiterm_ui::layer::frame(t("notes.ai.title"), 30.0)
            .track_focus(&self.focus)
            .child(div().text_color(c("txt2")).child(t("notes.ai.question")))
            .child(segments("ai-mode", &now, &modes, |m, _, cx| {
                ai::set_mode(*m);
                ai::sync("orbiterm-notes".into(), None, || {});
                cx.refresh_windows();
            }))
            .child(div().text_color(c("dim")).text_size(em(0.9)).child(t(match now {
                Mode::Off => "notes.ai.long.off",
                Mode::Read => "notes.ai.long.read",
                Mode::Write => "notes.ai.long.write",
            })))
            .when(!tools.is_empty(), |d| d.child(div().text_color(c("txt3")).child(tools.join("   "))))
            .when_some(last, |d, l| d.child(div().text_color(c("dim")).child(l)))
            .child(div().flex().justify_end().child(button("ai-done", t("common.done"), Look::Main).on_click(|_, window, cx| orbiterm_ui::layer::close_sheet(window, cx))))
            .into_any_element()
    }
}

fn state_hidden(cx: &App) -> usize {
    crate::state::library(cx).map_or(0, |l| l.hidden_count())
}

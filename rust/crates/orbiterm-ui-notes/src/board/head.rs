//! What stands above the squares: the search, the note deleted last, what AI may do, a new note; the first word about AI.
use orbiterm_ui::hand::Looks;
use super::*;
use crate::pop::{Hang, hang};

impl NotesBoard {
    /// How many notes there are, and how many are shown.
    pub(super) fn count(&self, shown: usize) -> String {
        let project = self.projects.iter().find(|p| Some(&p.dir) == self.scope.as_ref());
        let count = self.notes.len().to_string();
        match project {
            Some(p) => tp("notes.board.countOf", &[("shown", &shown.to_string()), ("count", &count), ("project", &p.label)]),
            None => tp("notes.board.count", &[("count", &count)]),
        }
    }

    pub(super) fn tools(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(pt(10.0))
            .child(
                div()
                    .id("notes-find")
                    .role(Role::SearchInput)
                    .aria_label(t("notes.board.searchAria"))
                    .flex()
                    .flex_1()
                    .items_center()
                    .min_w(pt(160.0))
                    .max_w(pt(300.0))
                    .h(pt(24.0))
                    .px(pt(9.0))
                    .border_1()
                    .border_color(crate::line())
                    .when(self.find.read(cx).focus_handle(cx).contains_focused(window, cx), |d| {
                        let lit = d.border_color(orbiterm_ui::hand::on());
                        if orbiterm_ui::hand::own() { lit } else { lit.shadow(crate::glow(0.3)) }
                    })
                    .bg(orbiterm_ui::hand::well(0.25))
                    .as_field()
                    .when(orbiterm_ui::hand::own(), |d| d.px(pt(4.0)))
                    .text_color(c("hi"))
                    .children(orbiterm_ui::hand::prompt(true))
                    .child(div().flex_1().min_w_0().child(Input::new(&self.find)))
                    .children(orbiterm_ui::controls::search_clear(&self.find, cx).map(|x| x.ml(pt(4.0)).size(pt(10.0)))),
            )
            .children(deleted(cx))
            .child(self.ai_chip(cx))
            .child(crate::topbtn("board-new", t("notes.board.new"), true).on_click(cx.listener(|b, _, _, cx| b.new_note(cx))))
    }

    /// What AI may do, with its card under it.
    fn ai_chip(&mut self, cx: &mut Context<Self>) -> Div {
        let chip = ai::chip(self.card.is_some(), cx)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|b, _, _, cx| {
                    // The press puts an open card away: its click must not bring it back.
                    b.closing = b.card.is_some();
                    cx.stop_propagation();
                }),
            )
            .on_click(cx.listener(|b, _, window, cx| {
                if !std::mem::take(&mut b.closing) {
                    b.open_card(window, cx);
                }
            }));
        let how = Hang { width: 360.0, past: 0.0, over: false, rim: ca("accent", 0.45), behind: true };
        div().relative().ml_auto().child(chip).children(self.card.as_ref().map(|(card, _)| deferred(hang(card.clone(), how)).with_priority(1)))
    }

    // The first word about AI: while some note has words, it is off, and nothing about it is open.
    pub(super) fn first_word(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let quiet = orbiterm_notes::ai::mode() == orbiterm_notes::ai::Mode::Off && self.card.is_none() && state::global(cx).is_some_and(|n| n.read(cx).asked.is_none());
        let hint = if quiet && self.notes.iter().any(|n| !n.lines.is_empty()) { *self.hint.get_or_insert_with(ai::hint_today) } else { false };
        hint.then(|| {
            let yes = cx.listener(|b: &mut Self, _: &ClickEvent, window, cx| b.open_card(window, cx));
            let no = cx.listener(|b: &mut Self, _: &ClickEvent, _, cx| {
                ai::hint_done();
                b.hint = Some(false);
                cx.notify();
            });
            ai::hint_card(f32::from(self.grid.2.size.width) < f32::from(pt(544.0)) && self.grid.2.size.width > px(0.0), yes, no)
        })
    }
}

/// The note deleted last, which can come back.
fn deleted(cx: &App) -> Option<Div> {
    let lib = state::library(cx)?;
    let name = lib.deleted_name()?;
    Some(
        div()
            .flex()
            .items_center()
            .gap(pt(6.0))
            .min_w_0()
            .text_color(c("dim"))
            .child(orbiterm_ui::one_line(tp("notes.board.deleted", &[("name", &name)])))
            .child(
                div()
                    .id("undo-delete")
                    .flex_none()
                    .px(pt(8.0))
                    .border_1()
                    .border_color(c("accent"))
                    .text_color(c("accent"))
                    .when(orbiterm_ui::hand::own(), |d| d.border_color(transparent_black()).as_key())
                    .cursor(shape::pointer())
                    .hover(|s| if orbiterm_ui::hand::own() { s.as_key_over() } else { s.bg(c("accent")).text_color(c("ink")) })
                    .role(Role::Button)
                    .aria_label(t("notes.board.undo"))
                    .on_click(move |_, _, _| {
                        lib.restore_note();
                    })
                    .child(t("notes.board.undo")),
            )
    )
}

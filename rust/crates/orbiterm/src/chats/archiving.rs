//! Archiving from the list: "Archived · Undo" at the panel's foot for a while after it, and the way to the archive under the saved chats.

use super::*;

/// How long "Undo" is there.
const STAYS: Duration = Duration::from_secs(5);

/// The strip's height with the room over it, in em.
pub(super) const UNDO: f32 = 0.6 + STRIP;
const STRIP: f32 = 2.8;

impl ChatsView {
    /// Archives through `change`; what it did can be undone.
    pub(super) fn archive(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut SidebarModel)) {
        let mut any = false;
        let from = self.at.clone();
        self.edit(cx, |m| any = m.archiving(change));
        if any {
            self.undo_from = from;
            self.undo_later(cx);
            ui::announce::announce(t("chats.undo.done"), ui::announce::Weight::Soon, cx);
            cx.notify();
        }
    }

    /// The strip goes in a while, but not from under the pointer or the keyboard.
    fn undo_later(&mut self, cx: &mut Context<Self>) {
        let window = self.window;
        self.undo = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STAYS).await;
            let _ = cx.update_window(window, |_, window, cx| {
                this.update(cx, |this: &mut Self, cx| {
                    if this.at_undo(window, cx) {
                        return this.undo_later(cx);
                    }
                    this.undo = None;
                    this.settle(cx);
                    cx.notify();
                })
            });
        }));
    }

    /// Whether the pointer or the keyboard is on the strip, as it is now: a list that isn't on the screen is told of neither.
    fn at_undo(&self, window: &Window, cx: &App) -> bool {
        let shown = crate::window::main_workspace(cx).is_none_or(|w| w.read(cx).shows_chats()) && !ui::layer::has_sheet(window, cx);
        let pointer = window.is_window_hovered() && self.undo_place.get().contains(&window.mouse_position());
        let keys = window.is_window_active() && self.focus.is_focused(window) && self.at == Some(Stop::Undo);
        shown && (pointer || keys)
    }

    pub(super) fn undo_archive(&mut self, cx: &mut Context<Self>) {
        self.undo = None;
        self.edit(cx, SidebarModel::undo_last_archive);
    }

    /// The arrow keys go on from "Undo" or "Archived (n)" once that is gone: where they archived, if it is back, or the last stop.
    pub(super) fn settle(&mut self, cx: &App) {
        if !matches!(self.at, Some(Stop::Archived | Stop::Undo)) {
            return;
        }
        let stops = self.stops(cx);
        if !self.at.as_ref().is_some_and(|at| stops.contains(at)) {
            self.at = self.undo_from.take().filter(|s| stops.contains(s)).or_else(|| stops.last().cloned());
            self.reach.set(true);
        }
    }

    /// The archive's row goes with the saved chats, unless there is no bar to open them with.
    pub(super) fn shows_archived(&self) -> bool {
        self.list.archived > 0 && (self.saved_shown || self.list.fold_hidden)
    }

    /// "Archived (n)", the way to the archive's window.
    pub(super) fn archived_row(&self, cx: &Context<Self>) -> impl IntoElement {
        let label = tp("chats.archived.row", &[("n", &self.list.archived.to_string())]);
        div()
            .id("chats-archived")
            .group("chats-archived")
            .relative()
            .children(self.ring(&Stop::Archived, px(0.0), 1.0))
            .flex()
            .items_center()
            .gap(em(0.6))
            .mt(em(0.9))
            .py(em(0.55))
            .px(em(0.5))
            .border_t_1()
            .border_color(ui::hair())
            .text_color(c("txt3"))
            .cursor(ui::shape::pointer())
            .hover(|s| s.text_color(c("hi")))
            .role(Role::Button)
            .aria_label(label.clone())
            .on_click(cx.listener(|_, _, window, cx| orbiterm_ui_settings::open_archive(window, cx)))
            .child(saved::sign(icons::ARCHIVE, 1.0, c("txt3")).group_hover("chats-archived", |s| s.text_color(c("hi"))))
            .child(one_line(label))
    }

    /// Always on screen, over the rows that go on under it.
    pub(super) fn undo_strip(&self, cx: &Context<Self>) -> impl IntoElement {
        let place = self.undo_place.clone();
        let strip = div()
            .relative()
            .child(canvas(move |own, _, _| place.set(own), |_, _, _, _| {}).absolute().inset_0())
            .block_mouse_except_scroll()
            .flex()
            .items_center()
            .justify_between()
            .gap(em(0.6))
            .h(em(STRIP))
            .pl(em(0.8))
            .pr(em(0.5))
            .border_1()
            .border_color(ca("accent", 0.55))
            .rounded(em(0.4))
            .bg(c("panel").opacity(1.0))
            .text_color(c("txt"))
            .child(one_line(t("chats.undo.done")))
            .child(
                div()
                    .id("undo-archive")
                    .relative()
                    .children(self.ring(&Stop::Undo, self.fs * 0.3, 1.0))
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(em(1.9))
                    .px(em(0.7))
                    .rounded(em(0.3))
                    .bg(ca("accent", 0.18))
                    .text_color(c("accent-soft"))
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor(ui::shape::pointer())
                    .hover(|s| s.text_color(c("hi")))
                    .role(Role::Button)
                    .aria_label(t("chats.undo.btn"))
                    .on_click(cx.listener(|this, _, _, cx| this.undo_archive(cx)))
                    .child(t("chats.undo.btn")),
            );
        ui::pinned::at_foot(div().pt(em(UNDO - STRIP)).child(strip), em(controls::FOOT))
    }
}

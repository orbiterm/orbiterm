//! How the window's parts are laid out: beside each other, and in a narrow window (`@media (max-width: 920px)`) with the dashboard in
//! front one under the other on a page that scrolls.

use super::*;
use crate::home::column::tall;

/// Keeps how tall the box around it is, for what is laid out from it with the next frame.
pub(crate) fn measured(known: std::rc::Rc<Cell<Pixels>>) -> impl IntoElement {
    canvas(
        move |b, window, _| {
            if known.replace(b.size.height) != b.size.height {
                window.refresh();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}

/// A part of the window that is drawn again only when something in it changed.
fn still<V: Render>(view: &Entity<V>, size: impl FnOnce(StyleRefinement) -> StyleRefinement) -> impl IntoElement {
    AnyView::from(view.clone()).cached(size(StyleRefinement::default()))
}

impl MainWindow {
    /// The top bar, the icons, the chats and the page or the terminals in front, and the last calls under them.
    pub(super) fn wide(&self, root: Div, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let chats_w = self.layout.read(cx).chats_width(window.viewport_size());
        // `#app.cloud-mode #chats`, `#app.git-mode #chats`: a page in front takes the chats list's room too.
        let front = self.workspace.read(cx).front_page();
        let chats_on = front.as_deref().is_none_or(|p| p == crate::workspace::HOME);
        let room = self.room.clone();
        // In a narrow window the bar has as many lines as it needs, over a page and over the terminals too.
        let top = if ui::scope::one_column(window.viewport_size().width) {
            ui::scope::fs(self.top.clone())
        } else {
            ui::scope::fs(still(&self.top, |s| s.h(top::height(window, cx)).w_full().flex_none()))
        };
        root.child(div().flex_none().px(cpx(8.0)).pt(cpx(8.0)).child(top))
            .child(self.request.clone())
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .px(cpx(8.0))
                    .pt(cpx(8.0))
                    .child(ui::scope::fs(still(&self.activity, |s| s.w(cpx(48.0)).h_full().flex_none())))
                    .child(div().w(cpx(8.0)).flex_none())
                    .children(chats_on.then(|| ui::scope::fs(still(&self.chats, |s| s.w(chats_w).h_full().flex_none()))))
                    .children(chats_on.then(|| self.chats_line(cx)))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(still(&self.workspace, |s| s.size_full()))
                            .child(canvas(move |b, _, _| room.set(b), |_, _, _, _| {}).absolute().size_full()),
                    ),
            )
            // `#ticker` stays under every page of the dashboard's frame, not under a terminal.
            .children(front.is_some().then(|| div().flex_none().px(cpx(8.0)).py(cpx(8.0)).child(ui::scope::fs(still(&self.ticker, |s| s.w_full().h(cpx(22.0)).flex_none())))))
    }

    fn chats_line(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("chats-line")
            .relative()
            .flex_none()
            .w(cpx(8.0))
            .h_full()
            .cursor_col_resize()
            .tooltip(ui::tip(format!("{} · {}", t("layout.grid.sess"), t("layout.grid.reset"))))
            .on_drag(ChatsLine, |_, _, _, cx| cx.new(|_| ChatsLine))
            .on_click(cx.listener(|this, ev: &ClickEvent, window, cx| {
                if ev.click_count() == 2 {
                    let screen = window.viewport_size();
                    this.layout.update(cx, |l, cx| l.set_chats_width(None, screen, cx));
                }
            }))
            .child(crate::home::moving::Light { id: "chats-line-light".into(), flat: false })
    }

    /// The dashboard's parts one under the other; the icons stay beside them.
    pub(super) fn column(&self, window: &Window, cx: &App) -> impl IntoElement + use<> {
        let gap = cpx(8.0);
        let screen = window.viewport_size();
        let page = self.layout.read(cx).stacked.get();
        // `position: sticky; top: 8px`
        let scrolled = self.page.offset().y.min(px(0.0));
        let icons = (gap * 2.0 + self.top_high.get() + scrolled).max(gap);
        let parts = div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(gap)
            .pl(cpx(56.0))
            .child(ui::scope::fs(still(&self.chats, |s| s.w_full().h(tall(window)).flex_none())))
            .child(div().flex_none().w_full().h(page.max(tall(window))).child(still(&self.workspace, |s| s.size_full())));
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(
                div().id("page").size_full().overflow_y_scroll().track_scroll(&self.page).child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(gap)
                        .p(gap)
                        .child(div().relative().flex_none().w_full().child(ui::scope::fs(self.top.clone())).child(self.request.clone()).child(measured(self.top_high.clone())))
                        .child(parts)
                        // Its row has no height of its own there: a line of the words and the frame.
                        .child(ui::scope::fs(still(&self.ticker, |s| s.w_full().h(cpx(13.0)).flex_none()))),
                ),
            )
            .child(div().absolute().left(gap).top(icons).w(cpx(48.0)).h(screen.height - gap * 2.0).child(ui::scope::fs(still(&self.activity, |s| s.size_full()))))
    }
}

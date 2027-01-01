//! The pieces every card is made of: the reply box, who it is from, the header strip, the words and the buttons.
use super::*;

impl NoticeStack {
    /// The reply's box at the foot of a message card: a `$`, the words, and ⏎.
    pub(super) fn reply_box(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let empty = self.reply.read(cx).value().trim().is_empty();
        let focused = self.reply.read(cx).focus_handle(cx).is_focused(window) && window.is_window_active();
        self.reply.update(cx, |r, _| r.set_editor_style(InputEditorStyle { foreground: c("hi"), muted_foreground: c("dim2"), caret: c("accent"), ..InputEditorStyle::default() }));
        div()
            .relative()
            .flex()
            .items_end()
            .gap(u(8.0))
            .mt(u(6.0))
            .mx(u(10.0))
            .mb(u(10.0))
            .px(u(8.0))
            .py(u(6.0))
            .rounded(u(6.0))
            .border_1()
            .border_color(if focused { c("accent") } else { ca("accent", 0.35) })
            .bg(black().opacity(0.42))
            .transition(ui::motion::ms(200))
            .when(focused, |d| d.shadow(vec![notice::light(ca("accent", 0.35), 14.0)]))
            .line_height(u(20.0))
            .child(div().flex_none().font_weight(FontWeight::BOLD).text_color(c("accent")).child(ui::glow::glow("$", 8.0, ca("accent", 0.8))))
            .child(div().flex_1().min_w_0().text_size(u(13.0)).text_color(c("hi")).child(Textarea::new(&self.reply)))
            .child(
                div()
                    .id("send")
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(u(20.0))
                    .px(u(7.0))
                    .rounded(u(3.0))
                    // Fainter as one piece while there is nothing to send: its sign stays as dark as it is.
                    .bg(ca("accent", if empty { 0.3 } else { 1.0 }))
                    .text_color(c("ink"))
                    .font_weight(FontWeight::BOLD)
                    .aria_label(t("messages.chat.send"))
                    .when(!empty, |d| d.cursor(pointer()).on_click(cx.listener(|this, _, window, cx| this.send(window, cx))))
                    .child("⏎"),
            )
    }

    pub(super) fn who(&self, who: &Who, cx: &mut Context<Self>) -> Div {
        // As they are now, if they are a friend by now.
        let now = self.store.read(cx).friend(&who.id).map(Who::from);
        let w = now.as_ref().unwrap_or(who);
        let name = if w.nick { &w.short } else { &w.handle };
        let shown = div().id("who").flex_none().child(name.clone()).when(w.nick, |d| d.tooltip(ui::tip(w.handle.clone())));
        whose()
            .child(dot(&w.presence, 9.0, c("panel")))
            .child(shown)
            .when(w.admin, |d| d.child(admin_mark(Mark::Small)))
            .when_some(w.xp.as_ref(), |d, x| d.child(level_chip(x.level)))
    }

    /// The strip at the top: what this is; who it is from; when; and its buttons.
    pub(super) fn head(&self, tag: Tag, glow: &str, who: AnyElement, at: Option<i64>, expand: bool, cx: &mut Context<Self>) -> Div {
        let glow = c(glow);
        let clock = at.map(|at| div().relative().ml_auto().flex_none().whitespace_nowrap().text_size(u(10.8)).text_color(c("dim")).child(notice::stamp(at as f64)).into_any_element());
        let alone = clock.is_none();
        let mut rest: Vec<AnyElement> = std::iter::once(who).chain(clock).collect();
        if expand {
            let mark = parts::drawing(icons::EXPAND, 13.0);
            rest.push(notice::button("expand", t("messages.openChat"), glow, mark).relative().on_click(cx.listener(|this, _, window, cx| this.open(window, cx))).into_any_element());
        }
        rest.push(self.shut(glow, cx).when(alone, |d| d.ml_auto()).into_any_element());
        notice::head(tag, rest)
    }

    /// The strip's ×.
    pub(super) fn shut(&self, glow: Hsla, cx: &mut Context<Self>) -> Stateful<Div> {
        notice::close(t("messages.close"), glow)
            .relative()
            .on_hover(cx.listener(|this, on: &bool, _, cx| {
                this.on_close = *on;
                cx.notify();
            }))
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.close(window, cx);
            }))
    }

    pub(super) fn words(&self, text: impl IntoElement) -> Stateful<Div> {
        div().id("words").pt(u(9.0)).px(u(12.0)).pb(u(4.0)).text_size(u(13.0)).line_height(relative(1.45)).text_color(c("hi")).child(text)
    }

    pub(super) fn actions(&self, a: Stateful<Div>, b: Stateful<Div>) -> Div {
        div().flex().gap(u(8.0)).pt(u(6.0)).px(u(12.0)).pb(u(12.0)).child(a).child(b)
    }

    pub(super) fn button(&self, id: &'static str, key: &str, main: bool) -> Stateful<Div> {
        let label = t(key);
        div()
            .id(id)
            .flex()
            .items_center()
            .h(u(26.0))
            .px(u(12.0))
            .rounded(u(4.0))
            .border_1()
            .map(|d| if main { d.border_color(c("accent")).bg(c("accent")).text_color(c("ink")).font_weight(FontWeight::BOLD) } else { d.border_color(ca("accent", 0.5)).text_color(c("txt")) })
            .cursor(pointer())
            .hover(move |s| if main { s.bg(c("accent-soft")) } else { s.border_color(c("accent")).text_color(c("hi")) }.shadow(vec![notice::light(ca("accent", 0.4), 10.0)]))
            .aria_label(label.clone())
            .child(label)
    }
}

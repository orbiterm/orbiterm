//! The foot of the window: how the sending goes or what went wrong, and the button that sends; what lies over it all while files
//! are dragged in.

use super::*;

fn send_key() -> &'static str {
    if cfg!(target_os = "macos") { "⌘↩" } else { "Ctrl+↩" }
}

impl FeedbackWindow {
    fn status(&self, chars: usize) -> Div {
        let n = self.files.len();
        if let Some(done) = self.up.as_ref().map(|up| up.now) {
            parts::with_piece("cloud.feedback.sendingN", "done", &[("n", &n.to_string())], div().text_color(c("hi")).font_weight(FontWeight::BOLD).child(done.to_string())).text_color(c("accent-soft"))
        } else if self.sending {
            div().text_color(c("accent-soft")).child(t("cloud.feedback.sending"))
        } else if let Some(e) = &self.error {
            div().text_color(c("red")).child(format!("✕ {e}"))
        } else if chars >= feedback::TEXT_MAX {
            div().text_color(c("amber")).child(format!("{chars} / {}", feedback::TEXT_MAX))
        } else if chars > feedback::TEXT_MAX - 400 {
            div().text_color(c("dim")).child(format!("{chars} / {}", feedback::TEXT_MAX))
        } else {
            div()
        }
    }

    pub(super) fn foot(&self, text: &str, cx: &Context<Self>) -> Div {
        let all = self.files.iter().map(|f| f.size).sum::<u64>().max(1);
        let sent = self.up.as_ref().map(|up| self.files.iter().zip(&up.sent).enumerate().map(|(i, (f, sent))| if i < up.now { f.size } else { (*sent).min(f.size) }).sum::<u64>());
        let can_send = !text.trim().is_empty() && !self.busy();
        let send = if can_send {
            chrome::pk_button("fbk-send", t("cloud.feedback.send"), true).on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)))
        } else {
            chrome::pk_off("fbk-send", t("cloud.feedback.send"))
        };
        let send = send.min_w(rem(4.25)).justify_center().tooltip(ui::tip(send_key()));
        chrome::pk_foot()
            .relative()
            .children(sent.map(|sent| div().absolute().left_0().right_0().top(px(-1.0)).h(px(2.0)).bg(ca("accent", 0.18)).child(div().h_full().w(relative(sent as f32 / all as f32)).bg(c("accent")))))
            .child(div().flex_1().min_w_0().child(self.status(text.chars().count()).line_height(relative(1.3)).line_clamp(2)))
            .child(send)
    }

    /// Files are over the window: how many of them would go.
    pub(super) fn drop_overlay(&self) -> Option<Div> {
        self.drag.map(|(count, room, video)| {
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .top(px(34.0))
                .p(rem(0.75))
                .bg(c("panel").opacity(0.82))
                .child(
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(rem(0.5))
                        .rounded(rem(0.625))
                        .border_2()
                        .border_color(ca("accent", 0.75))
                        .bg(ca("accent", 0.08))
                        .child(ui::icon(parts::DROP, 2.9, c("accent")))
                        .child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(rem(1.0)).child(tp("cloud.feedback.drop", &[("count", &count.to_string())])))
                        .child(div().text_color(c("txt3")).text_size(rem(0.75)).child(tp(if video { "cloud.feedback.dropFitVideo" } else { "cloud.feedback.dropFit" }, &[("count", &room.to_string())]))),
                )
        })
    }
}

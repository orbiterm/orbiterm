//! The foot of the window: how the sending goes or what went wrong, and the button that sends; what lies over it all while files
//! are dragged in.

use super::*;
use orbiterm_ui::gradient::{Far, spot};
use orbiterm_ui::notice::light;

fn send_key() -> &'static str {
    if cfg!(target_os = "macos") { "⌘↩" } else { "Ctrl+↩" }
}

impl FeedbackWindow {
    fn status(&self, chars: usize, cx: &App) -> Div {
        let n = self.files.len();
        // The page sets its pieces this far apart, in place of the spaces between them.
        let row = div().flex().gap(cpx(5.4));
        if let Some(done) = self.up.as_ref().map(|up| up.iter().flatten().filter(|g| matches!(g, Going::Ended(_))).count()) {
            let text = tp("cloud.feedback.sendingN", &[("done", "\u{1}"), ("n", &n.to_string())]);
            let (before, after) = text.split_once('\u{1}').unwrap_or((&text, ""));
            let piece = |s: &str| (!s.trim().is_empty()).then(|| s.trim().to_owned());
            let done = div().text_color(c("hi")).font_weight(FontWeight::BOLD).child(done.to_string());
            row.text_color(c("accent-soft")).children(piece(before)).child(done).children(piece(after)).child(chrome::waiting_dots(cx))
        } else if self.sending {
            row.text_color(c("accent-soft")).child(t("cloud.feedback.sending")).child(chrome::waiting_dots(cx))
        } else if let Some(e) = &self.error {
            row.text_color(c("red")).child(ui::shape::status_sign("", true)).child(e.clone())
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
        let sent = self.up.as_ref().map(|up| {
            let gone = |(f, going): (&Taken, &Option<Going>)| match going {
                Some(Going::Ended(_)) => f.size,
                Some(Going::Sent(sent)) => (*sent).min(f.size),
                None => 0,
            };
            self.files.iter().zip(up).map(gone).sum::<u64>() as f32 / all as f32
        });
        let can_send = !text.trim().is_empty() && !self.busy();
        let send = if can_send {
            chrome::pk_button("fbk-send", t("cloud.feedback.send"), true).on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)))
        } else {
            chrome::pk_off("fbk-send", t("cloud.feedback.send"))
        };
        let send = send.min_w(rem(4.25)).justify_center().tooltip(ui::tip(send_key()));
        chrome::pk_foot()
            .relative()
            .children(sent.map(|sent| {
                if hand::own() {
                    let done = ui::motion::toward("fbk-sent", sent, Duration::from_millis(200), move |k| hand::bar(k, c("accent"), hand::RAIL).unwrap_or_else(|| div().into_any_element())).curve(|t| t).calm();
                    return div().absolute().left_0().right_0().top(cpx(-3.0)).h(cpx(6.0)).child(done);
                }
                let done = div().h_full().bg(linear_gradient(90.0, linear_color_stop(c("accent"), 0.0), linear_color_stop(c("accent-soft"), 1.0))).shadow(vec![light(ca("accent", 0.8), 10.0)]);
                let done = ui::motion::toward("fbk-sent", sent, Duration::from_millis(200), move |k| done.w(relative(k)).into_any_element()).curve(|t| t).calm();
                div().absolute().left_0().right_0().top(px(-1.0)).h(cpx(2.0)).bg(ca("accent", 0.18)).child(done)
            }))
            .child(div().flex_1().min_w_0().overflow_hidden().child(self.status(text.chars().count(), cx).flex_nowrap().whitespace_nowrap()))
            .child(send)
    }

    /// Files are over the window: how many of them would go.
    pub(super) fn drop_overlay(&self, cx: &mut App) -> Option<Div> {
        self.drag.map(|(count, room, video)| {
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .top(cpx(34.0))
                .p(rem(0.75))
                .rounded_b(cpx(12.0))
                .bg(c("panel").opacity(0.82))
                .when(hand::own(), |d| d.top(cpx(24.0)).p(cpx(9.0)).bg(hand::over_page(black())))
                .child(
                    div()
                        .size_full()
                        .relative()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(rem(0.5))
                        .rounded(rem(0.625))
                        .border(cpx(2.0))
                        .border_dashed()
                        .border_color(hand::rim(0.75))
                        .map(|d| {
                            if hand::own() {
                                return d.border(cpx(1.0)).border_color(c("accent")).child(parts::glyph(parts::DROP, 32.0, c("accent")));
                            }
                            d.child(div().absolute().inset_0().child(spot(ca("accent", 0.16), (0.5, 0.45), Far::Parts(0.707, 0.778), 0.7)))
                                .child(div().absolute().inset_0().rounded(rem(0.5)).shadow(vec![BoxShadow { inset: true, ..light(ca("accent", 0.12), 30.0) }]))
                                .child(parts::shining(parts::DROP, 40.0, 10.0, 0.7, cx))
                        })
                        .child(div().text_color(c(hand::either("hi", "accent"))).font_weight(FontWeight::BOLD).text_size(rem(1.0)).line_height(relative(1.2)).child(ui::shape::spaced_line(&tp("cloud.feedback.drop", &[("count", &count.to_string())]), 0.02)))
                        .child(div().text_color(c("txt3")).text_size(rem(0.75)).child(tp(if video { "cloud.feedback.dropFitVideo" } else { "cloud.feedback.dropFit" }, &[("count", &room.to_string())]))),
                )
        })
    }
}

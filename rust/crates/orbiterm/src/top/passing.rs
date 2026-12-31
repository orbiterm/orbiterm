//! What goes by in the top bar: the last prompts, searches, edits and subagents, the oldest first.

use super::TopBar;
use crate::hub::Hub;
use crate::ui::{self, c, fmt, motion};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::i18n::lang;
use orbiterm_base::t;
use orbiterm_engine::view::{Event, EventC};
use orbiterm_model::streamer;
use orbiterm_ui::fade::{Edge, Faded, faded};
use orbiterm_ui::party;
use std::time::Duration;

/// How long it takes from the right edge until its end is out at the left.
const TURN: Duration = Duration::from_secs(55);

/// The text on its way. A new one starts with the next turn: under the eye it would jump.
#[derive(Default)]
pub(super) struct Passing {
    text: SharedString,
    /// Nothing went by yet.
    waits: bool,
    /// Streamer mode, party mode and the language it was made in: another one shows at once.
    made: (bool, bool, &'static str),
    next: Option<Task<()>>,
}

impl Passing {
    fn take(&mut self, texts: Vec<String>, cx: &mut Context<TopBar>) {
        let waits = texts.is_empty();
        let text: SharedString = if waits { t("app.marquee.wait") } else { texts.join(" \u{25c7} ").split_whitespace().collect::<Vec<_>>().join(" ") }.into();
        let made = (streamer::on(), party::on(), lang());
        if self.waits || self.text.is_empty() || self.made != made {
            *self = Passing { text, waits, made, next: None };
        } else if self.text != text && self.next.is_none() {
            let left = TURN.mul_f32(1.0 - motion::phase(TURN));
            self.next = Some(cx.spawn(async move |bar, cx| {
                cx.background_executor().timer(left).await;
                let _ = bar.update(cx, |bar, cx| {
                    bar.passing = Passing::default();
                    cx.notify();
                });
            }));
        }
    }

    /// It rests while another app is in front or a window lies over the dashboard.
    pub(super) fn element(&mut self, hub: &Entity<Hub>, window: &mut Window, cx: &mut Context<TopBar>) -> Faded {
        self.take(last(hub.read(cx)), cx);
        let rest = ui::front::rest(TURN, window, cx);
        let text = self.text.clone();
        let strip = canvas(
            |_, _, _| (),
            move |b, _, window, cx| {
                // No room for a letter.
                if b.size.width < px(1.0) {
                    return;
                }
                let style = window.text_style();
                let run = TextRun { len: text.len(), font: style.font(), color: c("dim"), background_color: None, underline: None, strikethrough: None };
                let line = window.text_system().shape_line(text, style.font_size.to_pixels(window.rem_size()), &[run], None);
                let tall = window.line_height();
                let scale = window.scale_factor();
                let top = (f32::from(b.center().y - tall / 2.0) * scale).round() / scale;
                let place = |x: Pixels| Transformation::translate(point(x, px(0.0)));
                let (from, to) = (b.size.width, -line.width());
                let way = match rest {
                    None => TimedTransformation::new(TURN).from(place(from)).to(place(to)).with_max_fps(60.0),
                    Some(at) => place(from + (to - from) * at).into(),
                };
                let at = point(b.left(), px(top));
                let whole = Bounds::new(at, size(line.width(), tall)).dilate(tall);
                if let Err(e) = window.with_timed(way, whole, |window| line.paint(at, tall, TextAlign::Left, None, window, cx)) {
                    tracing::debug!("what goes by isn't drawn: {e}");
                }
            },
        );
        faded(strip.flex_1().min_w_0().h_full()).edge(Edge::Left, |long| long * 0.06).edge(Edge::Right, |long| long * 0.06)
    }
}

fn last(hub: &Hub) -> Vec<String> {
    let mut texts: Vec<String> = hub.log.iter().rev().filter_map(|e| going(hub, e)).take(16).collect();
    texts.reverse();
    texts
}

fn going(hub: &Hub, e: &Event) -> Option<String> {
    let real = e.l.clone().unwrap_or_default();
    let cat = match &e.c {
        Some(EventC::Cat(c)) => c.as_str(),
        _ => "",
    };
    let label = |kind: &str| if streamer::on() { streamer::call(kind, &real) } else { real.clone() };
    let who = hub.session_name(&e.s);
    let who = if streamer::on() { streamer::project(&who) } else { who };
    match (e.k.as_str(), cat, e.n.as_deref().unwrap_or("")) {
        ("prompt", ..) if e.cmd != Some(true) => Some(format!("{who} › {}", fmt::clip(&label("prompt"), 90))),
        ("tool", "web", n) => Some(format!("{who} {} {}", if n == "WebSearch" { "⌕" } else { "↓" }, label("web"))),
        ("tool", "edit", _) => Some(format!("{who} ✎ {}", label("edit"))),
        ("tool", _, "Agent" | "Task") => Some(format!("{who} ◆ {}", label("agent"))),
        _ => None,
    }
}

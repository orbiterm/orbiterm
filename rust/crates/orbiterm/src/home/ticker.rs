//! `#ticker` as a view of its own: its blinking squares redraw this strip only, not the window around it.

use super::panels;
use crate::hub::{Hub, HubEvent};
use crate::ui::scope::cpx;
use crate::ui::{self, c, ca, em};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::t;
use std::time::Duration;

pub struct Ticker {
    hub: Entity<Hub>,
    _watch: Subscription,
}

impl Ticker {
    pub fn new(hub: Entity<Hub>, cx: &mut Context<Self>) -> Self {
        let _watch = cx.subscribe(&hub, |_, _, _: &HubEvent, cx| cx.notify());
        Ticker { hub, _watch }
    }
}

impl Render for Ticker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        ticker(self.hub.read(cx))
    }
}

/// `#ticker`: the last calls as squares, over the whole window's width under every column and page.
fn ticker(hub: &Hub) -> impl IntoElement {
    let items = hub.state.as_ref().map(|s| s.ticker.clone()).unwrap_or_default();
    let (run, err) = (items.iter().filter(|t| t.st == "run").count(), items.iter().filter(|t| t.st == "err").count());
    let label = |text: String| div().flex_none().text_color(c("dim2")).text_size(em(0.85)).child(text);
    div()
        .flex()
        .flex_row()
        .items_center()
        .flex_none()
        .h(cpx(22.0))
        .min_w_0()
        .px(cpx(8.0))
        .gap(cpx(8.0))
        .border_1()
        .border_color(ca("accent", 0.13))
        .bg(c("panel"))
        .child(label(t("app.ticker.label")))
        .child(div().flex().flex_1().min_w_0().overflow_hidden().justify_end().gap(cpx(2.0)).children(items.iter().enumerate().map(|(i, item)| {
            let color = panels::cat_color(&item.c);
            let square = div().id(("sq", i)).tooltip(ui::tip(format!("{} · {}", item.n, item.st))).flex_none().w(cpx(5.0)).h(cpx(11.0)).map(|d| match item.st.as_str() {
                "run" => d.border_1().border_color(color).opacity(0.9),
                "err" => d.bg(c("red")).shadow(vec![BoxShadow::new(px(0.0), px(0.0), c("red")).blur_radius(cpx(6.0))]),
                _ => d.bg(color.opacity(0.9)),
            });
            // `.sq.run`: `blink 0.6s steps(2) infinite` from the square's 0.9 to 0.25 at the middle: 0.9, 0.575, 0.25, 0.575.
            if item.st == "run" {
                ui::motion::looping(Duration::from_millis(600), move |k| square.opacity([0.9, 0.575, 0.25, 0.575][((k * 4.0) as usize).min(3)]).into_any_element()).into_any_element()
            } else {
                square.into_any_element()
            }
        })))
        .child(label(orbiterm_base::tp("app.ticker.meta", &[("run", &run.to_string()), ("err", &err.to_string())])))
}

//! `#ticker` as a view of its own: its blinking squares redraw this strip only, not the window around it.

use super::panels;
use crate::hub::{Hub, HubEvent};
use crate::ui::scope::cpx;
use crate::ui::{self, c, em};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::t;
use orbiterm_ui::shape;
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
    // Emir's are slices on a track, and its words small capitals.
    let track = shape::current().flat;
    let label = |text: String| {
        let words = div().flex_none().text_color(c("dim2"));
        if track && !orbiterm_ui::hand::own() { words.text_size(em(0.72)).child(shape::spaced(&shape::upper(&text), 0.1)) } else { words.text_size(em(0.85)).child(text) }
    };
    let (w, h, strength) = if track { (4.0, 12.0, 1.0) } else { (5.0, 11.0, 0.9) };
    div()
        .flex()
        .flex_row()
        .items_center()
        .flex_none()
        .w_full()
        .h_full()
        .min_w_0()
        .px(cpx(8.0))
        .gap(cpx(8.0))
        .border_1()
        .border_color(ui::hair())
        .bg(ui::glass())
        .child(label(t("app.ticker.label")))
        .child(div().flex().flex_1().min_w_0().overflow_hidden().justify_end().gap(cpx(2.0)).children(items.iter().enumerate().map(|(i, item)| {
            let color = panels::cat_color(&item.c);
            let square = div().id(("sq", i)).tooltip(ui::tip(format!("{} · {}", item.n, item.st))).flex_none().w(cpx(w)).h(cpx(h)).map(|d| match item.st.as_str() {
                "run" => d.border_1().border_color(color),
                "err" => d.bg(c("red")).opacity(strength).when(!track, |d| d.shadow(vec![BoxShadow::new(px(0.0), px(0.0), c("red")).blur_radius(cpx(6.0))])),
                _ => d.bg(color.opacity(strength)),
            });
            if item.st == "run" {
                ui::motion::blinking(Duration::from_millis(600), strength, move |k| square.opacity(k).into_any_element()).into_any_element()
            } else {
                panels::entering(item.id.clone(), if item.st == "err" { c("red") } else { color }, square)
            }
        })))
        .child(label(orbiterm_base::tp("app.ticker.meta", &[("run", &run.to_string()), ("err", &err.to_string())])))
}

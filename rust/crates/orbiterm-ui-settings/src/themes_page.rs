//! The Themes page: every theme as a small picture of the app, the one kept marked; a click keeps another.

use crate::appearance::mascot_rows;
use crate::kit;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::themes::{self, Theme};
use orbiterm_base::{t, tp};
use orbiterm_ui::pages::{self, Page};
use orbiterm_ui::{c, ca, em, icons, layer, panel_numbered};
use std::sync::Arc;

pub struct ThemesPage {
    focus: FocusHandle,
    scroll: ScrollHandle,
    /// The card the pointer or the arrows are on.
    lit: Option<usize>,
    columns: usize,
    _sub: Subscription,
}

pub fn open(window: &mut Window, cx: &mut App) {
    pages::show("themes", window, cx, |_, cx| cx.new(ThemesPage::new));
}

impl ThemesPage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let bus = crate::bus(cx);
        let sub = cx.subscribe(&bus, |_, _, _: &crate::Changed, cx| cx.notify());
        let at = themes::all().iter().position(|t| t.spec.id == themes::chosen().spec.id);
        ThemesPage { focus: cx.focus_handle(), scroll: ScrollHandle::new(), lit: at, columns: 3, _sub: sub }
    }

    fn keep(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(theme) = themes::all().get(i) else { return };
        if themes::choose(&theme.spec.id) {
            crate::changed(crate::Changed::Theme, cx);
        } else {
            layer::toast_error(t("cloud.themes.failed"), cx);
        }
    }

    fn step(&mut self, dx: isize, dy: isize, cx: &mut Context<Self>) {
        let n = themes::all().len() as isize;
        let at = self.lit.map_or(0, |i| i as isize);
        let next = (at + dx + dy * self.columns as isize).clamp(0, n - 1);
        self.lit = Some(next as usize);
        cx.notify();
    }
}

impl Page for ThemesPage {
    fn title(&self, _: &App) -> SharedString {
        t("cloud.view.themes").into()
    }

    fn icon(&self) -> &'static str {
        icons::PALETTE
    }
}

impl Focusable for ThemesPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// A theme's colour by token, for a picture of it.
fn tc(theme: &Theme, token: &str) -> Hsla {
    let x = theme.rgb(token);
    Rgba { r: x.r as f32, g: x.g as f32, b: x.b as f32, a: 1.0 }.into()
}

/// The little picture of the app in a theme's colours.
fn preview(theme: &Theme) -> Div {
    let line = |parts: Vec<(String, &str)>| div().flex().whitespace_nowrap().children(parts.into_iter().map(|(text, token)| div().text_color(tc(theme, token)).child(text)));
    div()
        .relative()
        .flex()
        .flex_col()
        .h(em(10.0))
        .overflow_hidden()
        .rounded(em(0.4))
        .border_1()
        .border_color(tc(theme, "accent").opacity(0.35))
        .bg(tc(theme, "bg"))
        .child(
            div()
                .flex()
                .items_center()
                .h(em(1.5))
                .px(em(0.6))
                .bg(tc(theme, "panel"))
                .border_b_1()
                .border_color(tc(theme, "accent").opacity(0.3))
                .text_size(em(0.7))
                .text_color(tc(theme, "accent"))
                .font_weight(FontWeight::BOLD)
                .child("ORBITERM"),
        )
        .child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(em(0.5))
                        .w(em(1.8))
                        .pt(em(0.6))
                        .bg(tc(theme, "surface"))
                        .children(["accent", "cyan", "warn"].map(|k| div().size(em(0.55)).rounded_full().bg(tc(theme, k)))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .px(em(0.7))
                        .py(em(0.5))
                        .bg(tc(theme, "code-bg"))
                        .text_color(tc(theme, "code-fg"))
                        .text_size(em(0.78))
                        .flex()
                        .flex_col()
                        .gap(em(0.1))
                        .child(line(vec![("\u{276f} ".into(), "a2"), ("git status".into(), "code-fg")]))
                        .child(line(vec![("  modified: app.js".into(), "a3")]))
                        .child(line(vec![("  new file: themes.json".into(), "a2")]))
                        .child(line(vec![("~/repo ".into(), "a6"), ("main ".into(), "a5")]).child(div().ml(px(2.0)).w(em(0.5)).h(em(1.0)).bg(tc(theme, "code-cursor")))),
                ),
        )
        .child(div().flex().h(em(0.6)).children((0..16).map(|i| div().flex_1().h_full().bg(tc(theme, &format!("a{i}"))))))
}

impl Render for ThemesPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let all = themes::all();
        let kept = themes::chosen().spec.id.clone();
        let width = f32::from(window.viewport_size().width) - 140.0;
        self.columns = ((width / 250.0) as usize).clamp(1, 6);
        let meta = {
            let m = tp("cloud.themes.meta", &[("count", &all.len().to_string())]);
            if cfg!(windows) { format!("{m} \u{b7} {}", t("cloud.themes.orbitKeeps")) } else { m }
        };
        let cards = all.iter().enumerate().map(|(i, theme): (usize, &Arc<Theme>)| {
            let on = theme.spec.id == kept;
            let lit = self.lit == Some(i);
            div()
                .id(("theme", i))
                .flex()
                .flex_col()
                .gap(em(0.5))
                .p(em(0.6))
                .rounded(em(0.6))
                .border_1()
                .cursor_pointer()
                .border_color(if lit || on { c("accent") } else { ca("accent", 0.18) })
                .bg(if lit { ca("accent", 0.08) } else { black().opacity(0.12) })
                .aria_label(if on { format!("{} \u{b7} {}", theme.spec.name, t("cloud.themes.active")) } else { theme.spec.name.clone() })
                .on_hover(cx.listener(move |p, over: &bool, _, cx| {
                    if *over && p.lit != Some(i) {
                        p.lit = Some(i);
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |p, _, _, cx| p.keep(i, cx)))
                .child(preview(theme))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(theme.spec.name.clone()))
                        .when(on, |d| d.child(div().text_color(c("accent")).font_weight(FontWeight::BOLD).text_size(em(0.8)).child(t("cloud.themes.active")))),
                )
        });
        let mascot = mascot_rows(cx);
        let body = div()
            .id("themes-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .p(em(1.0))
            .flex()
            .flex_col()
            .gap(em(1.0))
            .child(div().px(em(1.3)).rounded(em(0.8)).border_1().border_color(ca("accent", 0.2)).bg(black().opacity(0.24)).children(mascot.into_iter().map(|r| div().child(r))))
            .child(div().grid().grid_cols(self.columns as u16).gap(em(1.0)).children(cards));
        let _ = kit::rule;
        div()
            .id("themes")
            .key_context("Themes")
            .track_focus(&self.focus)
            .size_full()
            .p(em(0.6))
            .bg(c("bg"))
            .text_color(c("txt"))
            .on_key_down(cx.listener(|p, ev: &KeyDownEvent, _, cx| {
                match ev.keystroke.key.as_str() {
                    "left" => p.step(-1, 0, cx),
                    "right" => p.step(1, 0, cx),
                    "up" => p.step(0, -1, cx),
                    "down" => p.step(0, 1, cx),
                    "enter" | "space" => {
                        if let Some(i) = p.lit {
                            p.keep(i, cx);
                        }
                    }
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(panel_numbered(t("cloud.view.themes"), meta, Some(1)).size_full().child(body))
    }
}

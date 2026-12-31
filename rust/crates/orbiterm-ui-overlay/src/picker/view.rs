//! The picker's window: its keys, title and tool bar, and the way it comes up and goes like an old screen.

use super::around::{TILE_H, TILE_W};
use super::*;
use gpui_base::input::InputEditorStyle;
use crate::behind::{self, unzoomed};
use gpui_base::FocusTrapElement;
use orbiterm_base::paths;
use orbiterm_ui::crt::crt;
use orbiterm_ui::edge;

/// How high the window's title bar is.
pub(super) const TITLE: f32 = 34.0;

impl Picker {
    pub(super) fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.is_some() || self.closing.is_some() {
            return;
        }
        let m = ev.keystroke.modifiers;
        let n = self.visible.len();
        let cmd = m.platform || m.control;
        match ev.keystroke.key.as_str() {
            "escape" => self.cancel(false, window, cx),
            // As main has it: with a list, even Cmd+Down only moves the selection (its Cmd+Down "go in" is never reached).
            "down" if n > 0 => self.select(self.sel.map_or(0, |s| (s + 1).min(n - 1)), window, cx),
            "up" if cmd => self.up(window, cx),
            "up" if n > 0 => self.select(self.sel.map_or(0, |s| s.saturating_sub(1)), window, cx),
            "right" if self.sel.is_some() => {
                if let Some(p) = self.sel.and_then(|v| self.entry(v)).map(|e| e.path.clone()) {
                    self.go(p, None, window, cx);
                }
            }
            "left" if !self.filter.read(cx).focus_handle(cx).is_focused(window) => self.up(window, cx),
            "enter" => {
                if m.alt || (self.worktree && self.assign.is_none()) {
                    self.open_worktree(None, window, cx);
                } else {
                    self.choose(window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    /// How far something that goes round once in `seconds` is, 0 to 1.
    pub(super) fn turned(&self, seconds: f32) -> f32 {
        (self.opened.elapsed().as_secs_f32() / seconds).fract()
    }

    /// The title: the lights, the turning hexagon, the name and what it is for.
    fn title_bar(&self, cx: &mut Context<Self>) -> Div {
        let assign = self.assign;
        let label = if let Some(i) = assign { tp("picker.assign.for", &[("n", &(i + 1).to_string())]) } else {
            match self.for_slice {
                Some(i) => tp("shortcutsUi.for", &[("n", &(i + 1).to_string())]),
                None => t("overlay.choose"),
            }
        };
        if hand::own() {
            let close = hand::window_close("pk-close").aria_label(t("common.cancel")).tooltip(orbiterm_ui::tip(t("common.cancel"))).on_click(cx.listener(|this, _, window, cx| this.cancel(true, window, cx)));
            return hand::window_title(Some(close), None, &t(self.title), Some(div().text_color(c("txt3")).child(label).into_any_element()));
        }
        let light = |color: u32| div().size(px(12.0)).rounded_full().bg(rgb(color));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(9.0))
            .h(px(TITLE))
            .px(px(14.0))
            .relative()
            .rounded_t(px(12.0))
            .bg(linear_gradient(180.0, linear_color_stop(ca("accent", 0.14), 0.0), linear_color_stop(ca("accent", 0.0), 1.0)))
            .child(orbiterm_ui::chrome::title_grid(px(1.0)))
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .mr(px(4.0))
                    .child(light(0xff5f57).id("pk-close").cursor(shape::pointer()).aria_label(t("common.cancel")).tooltip(orbiterm_ui::tip(t("common.cancel"))).on_click(cx.listener(|this, _, window, cx| this.cancel(true, window, cx))))
                    .child(light(0xffbd2e))
                    .child(light(0x28c840)),
            )
            .child(hexagon())
            .child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).child(spaced(&t(self.title), 0.14)))
            .child(div().text_color(c("accent-soft")).child(label))
    }

    /// The row under the title: back, forward, up, the path, the filter and the hidden switch.
    fn toolbar(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let flat = |id: &'static str, text: &'static str, on: bool, label: String| {
            let b = div().id(id).flex().items_center().justify_center().w(px(26.0)).h(px(24.0)).border_1().border_color(hand::rim(0.35)).aria_label(label.clone()).tooltip(orbiterm_ui::tip(label)).child(text);
            if hand::own() {
                let b = b.border_color(transparent_black()).text_color(c("txt2")).font_weight(FontWeight::BOLD).as_key();
                return if on { b.cursor(shape::pointer()).hover(|d| d.as_key_over()) } else { b.opacity(0.45).cursor_default() };
            }
            if on { b.cursor(shape::pointer()).hover(|d| d.border_color(c("accent")).text_color(c("hi")).shadow(vec![shade(ca("accent", 0.45), 0.0, 10.0)])) } else { b.opacity(0.3).cursor_default() }
        };
        let cmd = if cfg!(windows) { "Ctrl+↑" } else { "⌘↑" };
        let parent = self.list.as_ref().is_some_and(|l| l.parent.is_some());
        let crumbs = self.crumbs(&tild(&self.cwd), &paths::home().to_string_lossy(), cx);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .h(px(36.0))
            .px(px(12.0))
            .pt(px(1.0))
            .relative()
            .map(|d| {
                if hand::own() {
                    return d.child(hand::dashes().absolute().bottom_0().left_0());
                }
                d.border_b_1().border_color(hand::rim(0.32)).bg(hand::well(0.25)).child(div().absolute().top_0().left_0().right_0().h(px(1.0)).bg(hand::rim(0.18)))
            })
            .child(flat("pk-back", "‹", !self.back.is_empty(), t("common.back")).when(!self.back.is_empty(), |d| d.on_click(cx.listener(|this, _, window, cx| {
                if let Some(p) = this.back.pop() {
                    this.go(p, Some("back"), window, cx);
                }
            }))))
            .child(flat("pk-fwd", "›", !self.fwd.is_empty(), t("picker.forward")).when(!self.fwd.is_empty(), |d| d.on_click(cx.listener(|this, _, window, cx| {
                if let Some(p) = this.fwd.pop() {
                    this.go(p, Some("fwd"), window, cx);
                }
            }))))
            .child(flat("pk-up", "↑", parent, tp("picker.up.title", &[("key", cmd)])).when(parent, |d| d.on_click(cx.listener(|this, _, window, cx| this.up(window, cx)))))
            .child(div().flex().flex_1().min_w_0().items_center().overflow_hidden().whitespace_nowrap().children(crumbs))
            .child(self.filter_field(window, cx))
            .child(
                div()
                    .id("pk-hidden")
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .cursor(shape::pointer())
                    .text_color(c("dim"))
                    .role(Role::CheckBox)
                    .aria_toggled(self.show_hidden.into())
                    .aria_label(t("picker.hidden"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_hidden = !this.show_hidden;
                        this.sel = None;
                        this.refilter();
                        cx.notify();
                    }))
                    .child(orbiterm_ui::controls::page_check(self.show_hidden, px))
                    .child(t("picker.hidden")),
            )
    }

    fn filter_field(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let focused = self.filter.read(cx).focus_handle(cx).is_focused(window);
        self.filter.update(cx, |f, _| f.set_editor_style(hand::typed(InputEditorStyle { foreground: c("hi"), muted_foreground: plain_hint(), ..InputEditorStyle::default() })));
        div()
            .flex()
            .flex_none()
            .items_center()
            .w(px(170.0))
            .h(px(24.0))
            .px(px(8.0))
            .border_1()
            .border_color(if focused { hand::on() } else { hand::rim(0.3) })
            .when(focused, |d| d.shadow(vec![shade(ca("accent", 0.35), 0.0, 10.0)]))
            .bg(hand::well(0.35))
            .text_color(c("hi"))
            .as_field()
            .gap(px(6.0))
            .children(hand::prompt(true))
            .child(div().flex_1().child(Input::new(&self.filter)))
    }

    fn window_panel(&mut self, (w, h): (f32, f32), calm: bool, window: &Window, cx: &mut Context<Self>) -> Div {
        let shimmer = if calm { 0.0 } else { self.turned(1.2) };
        let title_bar = self.title_bar(cx);
        let bar = self.toolbar(window, cx);
        let side = self.side(shimmer, cx);
        let list = self.list_el(shimmer, cx);
        let main = div().flex().flex_1().min_h_0().child(side).child(div().flex_1().min_w_0().child(list));
        let foot = self.foot(cx);
        let panel = layer::dialog_ground(div().rounded(px(12.0)), px(12.0))
            .id("pk")
            .flex()
            .flex_col()
            .flex_none()
            .w(px(w))
            .h(px(h))
            .shadow(vec![shade(black().opacity(0.6), 30.0, 90.0), shade(ca("accent", 0.3), 0.0, 40.0)])
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(title_bar)
            .child(bar)
            .child(main)
            .child(foot);
        let picture = div().relative().size_full().child(panel).child(edge::turning(5.0, 12.0, 2.0));
        div().relative().flex_none().w(px(w)).h(px(h)).child(crt(picture, self.opened, self.closing)).child(self.window_at.mark())
    }

    fn crumbs(&self, shown: &str, home: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        let win = cfg!(windows);
        let parts: Vec<&str> = if win { shown.split(['/', '\\']).filter(|p| !p.is_empty()).collect() } else { shown.split('/').enumerate().filter(|(i, p)| !p.is_empty() || *i == 0).map(|(_, p)| p).collect() };
        let mut acc = String::new();
        let last = parts.len().saturating_sub(1);
        for (i, part) in parts.iter().enumerate() {
            if i == 0 && *part == "~" {
                acc = home.to_owned();
            } else if win {
                acc = if i > 0 { format!("{}{}{part}", acc.trim_end_matches('\\'), '\\') } else { format!("{part}\\") };
            } else {
                acc = format!("{}/{part}", if acc == "/" { "" } else { &acc });
            }
            if i > 0 {
                out.push(div().text_color(hand::either(c("dim2"), hand::tree())).child("›").into_any_element());
            }
            let target = if i == 0 && part.is_empty() { "/".to_owned() } else { acc.clone() };
            out.push(
                div()
                    .id(("crumb", i))
                    .px(px(5.0))
                    .py(px(2.0))
                    .cursor(shape::pointer())
                    .text_color(if i == last { hand::heading(c("accent")) } else { c(hand::either("dim", "sky")) })
                    .when(i == last, |d| d.font_weight(FontWeight::BOLD))
                    .hover(|d| if hand::own() { d.text_color(hand::on()).underline() } else { d.text_color(c("hi")).bg(hand::touch(0.12)) })
                    .on_click(cx.listener(move |this, _, window, cx| this.go(target.clone(), None, window, cx)))
                    .child(if part.is_empty() { "/".to_owned() } else { (*part).to_owned() })
                    .into_any_element(),
            );
        }
        out
    }
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = window.viewport_size();
        let (vw, vh) = (f32::from(view.width), f32::from(view.height));
        let (w, h) = if self.around { ((860.0f32).min(vw - 2.0 * (TILE_W + 26.0) - 48.0), (540.0f32).min(vh - 2.0 * (TILE_H + 22.0) - 48.0)) } else { ((900.0f32).min(vw * 0.92), (580.0f32).min(vh * 0.84)) };
        let size = (w.max(520.0), h.max(320.0));
        let calm = cx.reduce_motion();
        let ms = |i: Instant| i.elapsed().as_secs_f32() * 1000.0;
        let quick = self.closing.is_some()
            || self.loading
            || ms(self.listed) < 520.0
            || self.tiled.is_some_and(|i| ms(i) < 160.0 + 13.0 * 32.0 + TILE_IN)
            || self.flash.is_some_and(|f| ms(f.1) < FLASH)
            || self.pops.iter().any(|p| ms(p.1) < HOT);
        if quick {
            window.request_animation_frame();
        } else if !calm && window.is_window_active() && self.moved.elapsed() < LIVELY && (self.assign.is_some() || self.hot.is_some_and(|i| self.slots.get(i).is_none_or(Option::is_none))) {
            self.tick = Some(slowly(cx));
        }
        if self.places.is_some() && self.places_lang != orbiterm_base::i18n::lang() {
            self.load_places(window, cx);
        }
        let window_el = self.window_panel(size, calm, window, cx);
        let body = if self.around { self.with_places(window_el, size, calm, cx) } else { window_el };
        let focus = self.root.clone();
        let gone = 1.0 - self.closing.map_or(0.0, |c| part(c, OFF.as_millis() as f32 - 200.0, 200.0));
        let page = div()
            .id("picker")
            .role(Role::Dialog)
            .aria_label(t(self.title))
            .absolute()
            .inset_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .font_family(mono())
            .text_size(px(12.0))
            .line_height(px(16.0))
            .text_color(c("txt"))
            .on_mouse_move(cx.listener(|this, _, _, cx| {
                // While it rests, a move sets the place being filled glowing again.
                if this.moved.elapsed() > LIVELY / 2 {
                    this.moved = Instant::now();
                    cx.notify();
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                if this.menu.is_none() {
                    this.cancel(false, window, cx);
                }
            }))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| this.key(ev, window, cx)))
            .map(|d| {
                if let Some(veil) = hand::veil() {
                    return d.child(veil.opacity(behind::come(self.opened) * gone));
                }
                d.children(behind::material(behind::come(self.opened) * gone)).child(div().absolute().inset_0().bg(black().opacity(0.18 * gone)))
            })
            .child(body)
            .children(self.menu.as_ref().map(|(m, _)| m.clone()))
            .focus_trap("picker-trap", &focus);
        unzoomed(page)
    }
}

/// The mark in the title bar, turning in its own light.
fn hexagon() -> impl IntoElement {
    let turn = TimedTransformation::new(Duration::from_secs(6)).from(Transformation::rotate(percentage(0.0))).to(Transformation::rotate(percentage(1.0))).always();
    let light = |svg: Svg| div().absolute().top(px(4.0)).left_0().child(svg.size(px(8.0)));
    div()
        .relative()
        .flex_none()
        .w(px(8.0))
        .h(px(16.0))
        .text_color(transparent_black())
        .child(div().absolute().inset_0().child(glow("⬡", 10.0, c("accent"))))
        .child(light(icon(crate::icons::HEXAGON, 0.0, c("accent")).with_timed_transformation(turn)))
}

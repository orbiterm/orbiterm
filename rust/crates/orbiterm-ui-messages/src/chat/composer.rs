//! The box at the foot: the field, its tools, the nudge button and its wait.
use super::*;
use crate::parts::UP_DOWN;

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Plain,
    /// Its mode is on, or its list open.
    On,
    /// It can't be used now.
    Still,
}

/// One of the three buttons beside the box; what is in it takes its colour.
fn well_tool(id: &'static str, label: String, title: String, tool: Tool) -> Stateful<Div> {
    let on = tool == Tool::On;
    if hand::own() {
        let button = div().id(id).flex().flex_none().items_center().justify_center().h(u(42.0)).cursor(if tool == Tool::Still { CursorStyle::Arrow } else { pointer() });
        return log::tool(button, on, tool == Tool::Still).aria_label(label).tooltip(ui::tip(title));
    }
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(u(42.0))
        .rounded(u(2.0))
        .bg(if on { ca("accent", 0.22) } else { ca("glass-top", 0.55) })
        .text_color(c(if on { "accent-soft" } else { "txt3" }))
        .cursor(if tool == Tool::Still { CursorStyle::Arrow } else { pointer() })
        .when(tool == Tool::Plain, |d| d.hover(|s| s.bg(ca("glass-top", 0.95)).text_color(c("hi"))))
        .aria_label(label)
        .tooltip(ui::tip(title))
}

/// How much of a nudge's wait is left, as a ring.
pub(super) fn ring(share: f32) -> impl IntoElement {
    canvas(|_, _, _| {}, move |b, _, window, _| {
        let r = (b.size.width / 2.0) - px(1.0);
        let mut arc = |from: f32, to: f32, color: Hsla| {
            let mut path = PathBuilder::stroke(px(2.0));
            let n = ((to - from) * 60.0).ceil().max(1.0) as usize;
            for i in 0..=n {
                let a = (from + (to - from) * i as f32 / n as f32) * std::f32::consts::TAU;
                let p = b.center() + point(r * a.sin(), -r * a.cos());
                if i == 0 { path.move_to(p) } else { path.line_to(p) }
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        };
        let share = share.clamp(0.0, 1.0);
        if share < 1.0 {
            arc(share, 1.0, ca("dim2", 0.95));
        }
        if share > 0.0 {
            arc(0.0, share, ca("accent-soft", 0.9));
        }
    })
    .absolute()
    .left(u(7.0))
    .top(u(7.0))
    .size(u(28.0))
}

impl ChatPage {
    /// While the nudge waits its button counts down once a second, only as long as this is drawn.
    pub(super) fn arm_clock(&mut self, waiting: bool, cx: &mut Context<Self>) {
        self.drawn = Instant::now();
        if !waiting {
            self.clock = None;
        } else if self.clock.is_none() {
            self.clock = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    let on = this.update(cx, |p, cx| {
                        let on = p.drawn.elapsed() < Duration::from_secs(3);
                        if !on {
                            p.clock = None;
                        }
                        cx.notify();
                        on
                    });
                    if !matches!(on, Ok(true)) {
                        break;
                    }
                }
            }));
        }
    }

    pub(super) fn nudge_button(&mut self, id: &str, name: &str, state: Nudge, cx: &mut Context<Self>) -> Stateful<Div> {
        let ready = state == Nudge::Ready;
        let wait = match state {
            Nudge::Wait(s) => Some((s.to_string(), s as f32 / 60.0)),
            Nudge::Streak(s) => Some((format!("{}m", (s + 59) / 60), s as f32 / 600.0)),
            _ => None,
        };
        let s = self.store.read(cx);
        let price = s.me.nudge_price.filter(|_| matches!(state, Nudge::Ready | Nudge::Orb)).map(|p| orbs::orb_text(p, false));
        let why = state.text(name, s);
        let (label, title) = match (&state, &price) {
            (Nudge::Ready, Some(p)) => {
                let v = [("name", name), ("price", p.as_str())];
                (tp("messages.ndg.aria.ready.price", &v), tp("messages.ndg.title.ready.price", &v))
            }
            (Nudge::Ready, None) => (tp("messages.ndg.aria.ready", &[("name", name)]), tp("messages.ndg.title.ready", &[("name", name)])),
            (Nudge::Wait(s), _) => (tp("messages.ndg.aria.wait", &[("name", name), ("count", &s.to_string())]), why),
            (Nudge::Streak(s), _) => (tp("messages.ndg.aria.streak", &[("name", name), ("count", &((s + 59) / 60).to_string())]), why),
            _ => (tp("messages.ndg.aria.other", &[("name", name), ("why", why.trim_end_matches('.'))]), why),
        };
        let id = id.to_owned();
        let own = hand::own();
        let mark = parts::drawing(NUDGE, 22.0).when(!ready && !own, |d| d.opacity(0.32));
        well_tool("nudge", label, title, if ready { Tool::Plain } else { Tool::Still })
            .relative()
            .ml(u(hand::either(4.0, 0.0)))
            .gap(u(5.0))
            .when(price.is_some(), |d| d.w_auto().pl(u(8.0)).pr(u(hand::either(10.0, 8.0))))
            .when(wait.is_none(), |d| d.child(mark))
            .when_some(price.clone().filter(|_| own), |d, p| d.child(div().text_size(u(12.0)).line_height(relative(1.0)).text_color(c(if ready { "amber" } else { "txt3" })).child(p)))
            .when_some(price.filter(|_| !own), |d, p| d.child(div().font_family(ui::sysmono()).font_weight(FontWeight::SEMIBOLD).text_size(u(11.0)).line_height(relative(1.0)).text_color(if ready { c("accent-pale") } else { ca("txt3", 0.8) }).child(p)))
            .when_some(wait.clone().filter(|_| own), |d, (left, share)| d.child(log::wait_bar(share)).child(div().mb(u(6.0)).font_weight(FontWeight::BOLD).text_size(u(12.0)).line_height(relative(1.0)).text_color(c("amber")).child(left)))
            .when_some(wait.filter(|_| !own), |d, (left, share)| d.child(ring(share)).child(div().font_weight(FontWeight::BOLD).text_size(u(11.0)).line_height(relative(1.0)).text_color(c("txt2")).child(left)))
            .on_click(cx.listener(move |this, _, _, cx| this.store.update(cx, |m, cx| m.nudge(&id, cx))))
    }

    pub(super) fn composer(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (name, state, waiting) = {
            let s = self.store.read(cx);
            (s.name_of(id), s.friend(id).map(|f| s.nudge_state(f)), s.waits_for(id))
        };
        let gone = state.is_none() && !waiting;
        self.arm_clock(matches!(state, Some(Nudge::Wait(_) | Nudge::Streak(_))), cx);
        let holder = if waiting { String::new() } else if gone { t("messages.holder.gone") } else if self.code { t("messages.holder.code") } else { tp("messages.holder.message", &[("name", &name)]) };
        if self.holder.as_ref().is_none_or(|h| h.0 != holder || h.1 != gone) {
            self.input.update(cx, |i, cx| {
                i.set_placeholder(holder.clone(), window, cx);
                i.set_disabled(gone, cx);
            });
            self.holder = Some((holder, gone));
        }
        // A clear field in the box's own colour (`background: transparent`, caret and placeholder as the page's).
        self.input.update(cx, |i, _| {
            i.set_editor_style(orbiterm_ui::hand::typed(InputEditorStyle {
                foreground: c("hi"),
                muted_foreground: c("faint"),
                background: gpui::black().opacity(0.004),
                border: gpui::black().opacity(0.004),
                caret: c("accent"),
                ..InputEditorStyle::default()
            }))
        });
        let can_send = !gone && !self.input.read(cx).value().trim().is_empty();
        let focused = self.input.read(cx).focus_handle(cx).is_focused(window);
        let nudge = match state {
            Some(s) => Some(self.nudge_button(id, &name, s, cx)),
            None => waiting.then(|| well_tool("nudge", t("messages.chat.nudge"), t("messages.chat.nudgeTitle"), Tool::Plain).ml(u(4.0)).child(parts::drawing(NUDGE, 22.0))),
        };
        let reply = self.reply_strip(&name, cx);
        let code_bar = self.code_bar(window, cx);
        let suggest = self.suggestions(cx);
        let send = self.send_button(can_send, cx);
        let field = self.field(gone, focused, send, cx);
        let well = self.well(nudge, cx);
        let tall = (window.viewport_size().height.as_f32() - 150.0).min(300.0);
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .when(!hand::own(), |d| {
                d.shadow(vec![BoxShadow { color: ca("accent", 0.08), offset: point(px(0.0), px(-1.0)), blur_radius: px(0.0), spread_radius: px(0.0), inset: false }])
                    // The window's own round corners.
                    .rounded_b(px(10.0))
                    .bg(ca("panel", 0.92))
            })
            .children(reply)
            .children(code_bar)
            .children(suggest)
            .child(div().flex().items_end().gap(u(8.0)).map(|d| if hand::own() { d.pt(u(4.0)).px(u(8.0)) } else { d.pt(u(6.0)).px(u(6.0)) }).pb(u(8.0)).child(field).child(well))
            .children(self.picker.as_ref().map(|(p, _)| div().absolute().left(u(6.0)).right(u(6.0)).bottom(relative(1.0)).mb(u(4.0)).h(u(tall)).flex().justify_end().child(div().w(u(360.0)).h_full().child(p.clone()))))
    }

    /// The strip above the box that says what is being answered.
    fn reply_strip(&self, name: &str, cx: &mut Context<Self>) -> Option<Div> {
        self.reply.clone().map(|q| {
            let who = if q.who == "me" { t("messages.reply.self") } else { tp("messages.reply.to", &[("name", name)]) };
            let text = if q.text.is_empty() { "…".to_owned() } else { q.text };
            let drop = parts::cross("unreply", t("messages.chat.unreplyTitle")).on_click(cx.listener(|this, _, _, cx| {
                this.reply = None;
                cx.notify();
            }));
            if hand::own() {
                return div().flex().flex_none().items_center().gap(u(8.0)).mt(u(6.0)).mx(u(8.0)).child(log::quoted(who, text).flex_1()).child(drop);
            }
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(u(8.0))
                .mt(u(6.0))
                .mx(u(6.0))
                .py(u(4.0))
                .pl(u(9.0))
                .pr(u(4.0))
                .border_l_2()
                .border_color(c("accent"))
                .rounded_r(u(3.0))
                .bg(ca("deep", 0.45))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .text_size(u(12.0))
                        .line_height(u(16.0))
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(c("accent-soft")).child(who))
                        .child(one_line(text).text_color(c("dim"))),
                )
                .child(drop)
        })
    }

    /// The bar of code mode: its language and "send as text".
    fn code_bar(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        self.code.then(|| {
            // Too narrow for it all, the words of both texts go under each other, each word whole.
            let words = |text: String, weight: FontWeight| {
                let font = Font { weight, ..gpui::font(mono()) };
                let least = parts::longest_word(&text, font, u(11.0), window);
                div().min_w(least).font_weight(weight).child(text)
            };
            let small = |id: &'static str, title: &str| {
                div()
                    .id(id)
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(u(5.0))
                    .h(u(24.0))
                    .px(u(8.0))
                    .rounded(u(3.0))
                    .border_1()
                    .map(|d| if hand::own() { d.text_color(c("txt2")).as_key() } else { d.border_color(ca("accent", 0.35)).bg(ca("deep", 0.35)).text_color(c("txt")) })
                    .cursor(pointer())
                    .hover(|s| if hand::own() { s.as_key_over() } else { s.border_color(c("accent")).text_color(c("hi")) })
                    .aria_label(t(title))
                    .tooltip(ui::tip(t(title)))
            };
            // As wide as its longest language, as a browser's list is; WebKit on the Mac draws it its own way.
            let names: Vec<String> = std::iter::once(t("messages.lang.guess")).chain(text::LANGS.iter().map(|l| text::lang_name(l))).collect();
            let longest = names.into_iter().max_by_key(|n| n.chars().count()).unwrap_or_default();
            let lang = if self.lang.is_empty() { t("messages.lang.guess") } else { text::lang_name(&self.lang) };
            let lang = div().relative().whitespace_nowrap().child(div().invisible().child(longest)).child(div().absolute().left_0().top_0().child(lang));
            let list = small("lang", "messages.chat.langTitle").when(!hand::own(), |d| d.bg(ca("deep", 0.55))).child(lang);
            let list = if hand::own() { list.child(ui::icon(icons::CHEVRON_DOWN, 8.0 / ui::TEXT, c("sky"))) } else if cfg!(target_os = "macos") { list.h(u(18.0)).rounded(u(5.0)).gap(u(7.0)).pr(u(4.0)).child(parts::drawing(UP_DOWN, 9.0)) } else { list.child(ui::icon(icons::CHEVRON_DOWN, 0.6, c("dim"))) };
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(u(8.0))
                .mt(u(6.0))
                .mx(u(hand::either(6.0, 8.0)))
                .font_family(mono())
                .text_size(u(11.0))
                .line_height(relative(1.4))
                .text_color(c("dim"))
                .child(words(ui::tagged::plain(&t("messages.chat.codeLabel"), &[]), FontWeight::BOLD).text_color(c("accent")))
                .child(list.on_click(cx.listener(|this, ev: &ClickEvent, window, cx| {
                    let page = cx.entity();
                    let pick = move |l: &'static str| {
                        let page = page.clone();
                        move |_: &mut Window, cx: &mut App| {
                            page.update(cx, |p, cx| {
                                p.lang = l.to_owned();
                                p.keep_draft(cx);
                                cx.notify();
                            })
                        }
                    };
                    let mut items = vec![Item::new(t("messages.lang.guess"), pick(""))];
                    items.extend(text::LANGS.iter().map(|l| Item::new(text::lang_name(l), pick(l))));
                    let menu = Menu::open(items, ev.position(), window, cx);
                    this.show_menu(menu, cx);
                })))
                .child(words(t("messages.chat.codeKeys"), FontWeight::NORMAL).flex_1().text_color(c(hand::either("faint", "txt3"))))
                .child(small("as-text", "messages.chat.asTextTitle").child(t("messages.chat.asText")).on_click(cx.listener(|this, _, window, cx| this.switch_mode(false, window, cx))))
        })
    }

    /// The emoji that fit the `:word` being typed.
    fn suggestions(&self, cx: &mut Context<Self>) -> Option<Div> {
        (!self.suggest.is_empty()).then(|| {
            let each = self.suggest.iter().enumerate().map(|(i, e)| {
                div()
                    .id(("suggest", i))
                    .flex()
                    .items_center()
                    .gap(u(5.0))
                    .h(u(26.0))
                    .px(u(8.0))
                    .rounded(u(3.0))
                    .border_1()
                    .map(|d| match i == self.suggest_at {
                        true if hand::own() => d.border_color(transparent_black()).bg(hand::pick(0.0)).text_color(hand::on()),
                        true => d.border_color(c("accent")).bg(ca("accent", 0.14)),
                        false => d.border_color(transparent_black()),
                    })
                    .hover(|s| if hand::own() { s.bg(hand::pick(0.0)).text_color(hand::on()) } else { s.border_color(c("accent")).bg(ca("accent", 0.14)) })
                    .cursor(pointer())
                    .aria_label(e.name.clone())
                    .child(div().text_size(u(17.0)).child(e.ch.clone()))
                    .child(e.codes.first().unwrap_or(&e.name).clone())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.take_suggestion(i, window, cx);
                        this.focus_box(window, cx);
                    }))
            });
            div()
                .flex()
                .flex_none()
                .flex_wrap()
                .items_center()
                .gap(u(4.0))
                .mt(u(6.0))
                .mx(u(6.0))
                .p(u(4.0))
                .rounded(u(4.0))
                .border_1()
                .border_color(orbiterm_ui::hand::rim(0.3))
                .bg(ca("bg", 0.92))
                .when(hand::own(), |d| d.mx(u(8.0)).as_float())
                .text_size(u(12.0))
                .line_height(u(18.0))
                .children(each)
                .child(div().ml_auto().pr(u(4.0)).text_size(u(10.0)).text_color(c(hand::either("faint", "txt3"))).child(t("messages.emoji.pick")))
        })
    }

    fn send_button(&self, can_send: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id("send")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(u(40.0))
            .m(u(3.0))
            .rounded(u(3.0))
            .aria_label(t("messages.chat.send"))
            .tooltip(ui::tip(t("messages.chat.sendTitle")))
            .map(|d| if hand::own() { log::send(d.child(parts::drawing(SEND, 16.0)), can_send) } else { d.child(ui::icon(SEND, 20.0 / ui::TEXT, c(if can_send { "ink" } else { "dim" }))) })
            .when(can_send && hand::own(), |d| d.cursor(pointer()).on_click(cx.listener(Self::send_click)))
            .when(!hand::own(), |d| {
                if !can_send {
                    return d.bg(ca("dim2", 0.45));
                }
                d.bg(linear_gradient(135.0, linear_color_stop(c("accent-soft"), 0.0), linear_color_stop(c("accent"), 1.0)))
                    .cursor(pointer())
                    .transition(ui::motion::ms(120).gradients())
                    .hover(|s| s.bg(linear_gradient(135.0, linear_color_stop(ui::lit(c("accent-soft"), 1.12), 0.0), linear_color_stop(ui::lit(c("accent"), 1.12), 1.0))))
                    .on_click(cx.listener(Self::send_click))
            })
    }

    fn send_click(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.send(window, cx);
        self.focus_box(window, cx);
    }

    /// The text field with its send button.
    fn field(&mut self, gone: bool, focused: bool, send: Stateful<Div>, cx: &mut Context<Self>) -> Div {
        // An empty box is as tall as its wrapped hint, as a browser's text area is (messages.js growChat takes its scrollHeight): WebKit
        // counts the hint's rows from the top padding down, Chromium adds the bottom padding too.
        self.hint = if gone { 0 } else { self.input.read(cx).hint_rows() };
        let (rows, pad_bottom) = (self.hint.max(1) as f32, if cfg!(target_os = "macos") && self.hint >= 2 { 0.0 } else { 12.0 });
        let most = if self.code { 220.0 } else { 120.0 } - pad_bottom;
        let empty = self.input.read(cx).value().is_empty();
        let hint_h = (self.hint >= 2).then(|| (18.0 * rows).min(most - 12.0));
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_end()
            .rounded(u(3.0))
            .relative()
            .map(|d| {
                if hand::own() {
                    let edge = if focused && !gone { hand::on() } else { orbiterm_ui::line() };
                    // The prompt stands before the first line, however many there are.
                    let prompt = hand::prompt(false).map(|p| p.self_start().mt(u(13.0)).ml(u(6.0)).mr_0().text_size(u(12.0)).line_height(u(18.0)));
                    return d.border_1().border_color(edge).as_field().children(prompt);
                }
                d.bg(ca("deep", 0.8))
                    .shadow(vec![BoxShadow { color: c("deep"), offset: point(px(0.0), px(0.0)), blur_radius: px(4.0), spread_radius: px(0.0), inset: true }])
                    // The focus ring lies outside the box (`0 0 0 1px`), so it is a frame of its own, not a shadow under the fill.
                    .child(div().absolute().inset(px(-1.0)).rounded(u(4.0)).border_1().border_color(ca("accent", if focused && !gone { 0.55 } else { 0.0 })).transition(ui::motion::ms(150)))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .my(u(2.0))
                    .pb(u(pad_bottom))
                    .pl(u(8.0))
                    // A line of code runs on to the edge, a text wraps before it.
                    .pr(u(if self.code { 0.0 } else { 4.0 }))
                    .text_color(c("hi"))
                    .line_height(u(18.0))
                    .map(|d| if self.code { d.font_family(mono()).text_size(u(12.0)) } else { d.text_size(u(hand::either(14.0, 12.0))) })
                    // At its limit the space above the text scrolls away with it.
                    .child(div().flex().flex_col().max_h(u(most)).child(div().h(u(12.0)).min_h_0()).child(div().flex().flex_col().flex_none().when_some(hint_h, |d, h| d.h(u(h))).map(|d| if gone && empty { d.text_color(c("faint")).child(t("messages.holder.gone")) } else { d.child(Textarea::new(&self.input)) }))),
            )
            .child(send)
    }

    /// The three tools beside the field.
    fn well(&self, nudge: Option<Stateful<Div>>, cx: &mut Context<Self>) -> Div {
        let picking = self.picker.is_some();
        let mode = |on: bool| if on { Tool::On } else { Tool::Plain };
        div()
            .flex()
            .flex_none()
            .map(|d| if hand::own() { d.py(u(1.0)) } else { d.gap(u(2.0)).p(u(2.0)).rounded(u(3.0)).bg(ca("deep", 0.55)).shadow(vec![BoxShadow::new(px(0.0), px(0.0), c("deep")).blur_radius(px(4.0)).inset()]) })
            .child(well_tool("emoji", t("messages.chat.emoji"), t("messages.chat.emojiTitle"), mode(picking)).child(parts::drawing(EMOJI, 22.0)).on_click(cx.listener(|this, _, window, cx| {
                if !this.close_picker(true, window, cx) {
                    this.open_picker(window, cx);
                }
            })))
            .child(
                well_tool("code", t("messages.chat.code"), t("messages.chat.codeTitle"), mode(self.code))
                    .child(parts::drawing(CODE, 22.0))
                    .on_click(cx.listener(|this, _, window, cx| this.switch_mode(!this.code, window, cx))),
            )
            .children(nudge)
    }
}

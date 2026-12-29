//! The box at the foot: the field, its tools, the nudge button and its wait.
use super::*;

/// One of the three buttons beside the box.
pub(super) fn well_tool(id: &'static str, label: String, title: String, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(u(42.0))
        .rounded(u(2.0))
        .bg(if on { ca("accent", 0.22) } else { ca("glass-top", 0.55) })
        .when(!on, |d| d.hover(|s| s.bg(ca("glass-top", 0.95))))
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
        let col = c("txt3");
        well_tool("nudge", label, title, false)
            .relative()
            .ml(u(4.0))
            .gap(u(5.0))
            .when(price.is_some(), |d| d.w_auto().pl(u(8.0)).pr(u(10.0)))
            .map(|d| if ready { d.cursor(pointer()) } else { d.cursor(CursorStyle::Arrow) })
            .when(wait.is_none(), |d| d.child(svg().data(NUDGE.as_bytes()).size(u(22.0)).flex_none().text_color(if ready { col } else { col.opacity(0.32) })))
            .when_some(price, |d, p| d.child(div().font_family(mono()).font_weight(FontWeight::SEMIBOLD).text_size(u(11.0)).line_height(relative(1.0)).text_color(if ready { c("accent-pale") } else { col.opacity(0.8) }).child(p)))
            .when_some(wait, |d, (left, share)| d.child(ring(share)).child(div().font_weight(FontWeight::BOLD).text_size(u(11.0)).line_height(relative(1.0)).text_color(c("txt2")).child(left)))
            .on_click(cx.listener(move |this, _, _, cx| this.store.update(cx, |m, cx| m.nudge(&id, cx))))
    }

    pub(super) fn composer(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (name, state) = {
            let s = self.store.read(cx);
            (s.name_of(id), s.friend(id).map(|f| s.nudge_state(f)))
        };
        let gone = state.is_none();
        self.arm_clock(matches!(state, Some(Nudge::Wait(_) | Nudge::Streak(_))), cx);
        let holder = if gone { t("messages.holder.gone") } else if self.code { t("messages.holder.code") } else { tp("messages.holder.message", &[("name", &name)]) };
        if self.holder.as_ref().is_none_or(|h| h.0 != holder || h.1 != gone) {
            self.input.update(cx, |i, cx| {
                i.set_placeholder(holder.clone(), window, cx);
                i.set_disabled(gone, cx);
            });
            self.holder = Some((holder, gone));
        }
        // A clear field in the box's own colour (`background: transparent`, caret and placeholder as the page's).
        self.input.update(cx, |i, _| {
            i.set_editor_style(InputEditorStyle {
                foreground: c("hi"),
                muted_foreground: c("faint"),
                background: gpui::black().opacity(0.004),
                border: gpui::black().opacity(0.004),
                caret: c("accent"),
                ..InputEditorStyle::default()
            })
        });
        let can_send = !gone && !self.input.read(cx).value().trim().is_empty();
        let focused = self.input.read(cx).focus_handle(cx).is_focused(window);
        let nudge = state.map(|s| self.nudge_button(id, &name, s, cx));
        let reply = self.reply.clone().map(|q| {
            let who = if q.who == "me" { t("messages.reply.self") } else { tp("messages.reply.to", &[("name", &name)]) };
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
                        .child(one_line(if q.text.is_empty() { "…".to_owned() } else { q.text }).text_color(c("dim"))),
                )
                .child(ui::icon_button("unreply", icons::CLOSE, t("messages.chat.unreplyTitle")).on_click(cx.listener(|this, _, _, cx| {
                    this.reply = None;
                    cx.notify();
                })))
        });
        let code_bar = self.code.then(|| {
            let small = |id: &'static str, title: &str, label: String| {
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
                    .border_color(ca("accent", 0.35))
                    .bg(ca("deep", 0.35))
                    .text_color(c("txt"))
                    .cursor(pointer())
                    .hover(|s| s.border_color(c("accent")).text_color(c("hi")))
                    .aria_label(t(title))
                    .tooltip(ui::tip(t(title)))
                    .child(label)
            };
            let lang = if self.lang.is_empty() { t("messages.lang.guess") } else { text::lang_name(&self.lang) };
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(u(8.0))
                .mt(u(6.0))
                .mx(u(6.0))
                .font_family(mono())
                .text_size(u(11.0))
                .text_color(c("dim"))
                .child(div().font_weight(FontWeight::BOLD).text_color(c("accent")).child(ui::tagged::plain(&t("messages.chat.codeLabel"), &[])))
                .child(small("lang", "messages.chat.langTitle", lang).child(ui::icon(icons::CHEVRON_DOWN, 0.6, c("dim"))).on_click(cx.listener(|this, ev: &ClickEvent, window, cx| {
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
                .child(one_line(t("messages.chat.codeKeys")).flex_1().text_color(c("faint")))
                .child(small("as-text", "messages.chat.asTextTitle", t("messages.chat.asText")).on_click(cx.listener(|this, _, window, cx| this.switch_mode(false, window, cx))))
        });
        let suggest = (!self.suggest.is_empty()).then(|| {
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
                    .map(|d| if i == self.suggest_at { d.border_color(c("accent")).bg(ca("accent", 0.14)) } else { d.border_color(transparent_black()) })
                    .hover(|s| s.border_color(c("accent")).bg(ca("accent", 0.14)))
                    .cursor(pointer())
                    .aria_label(e.name.clone())
                    .child(div().text_size(u(17.0)).child(e.ch.clone()))
                    .child(format!(":{}", e.codes.first().unwrap_or(&e.name)))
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
                .border_color(ca("accent", 0.3))
                .bg(ca("bg", 0.92))
                .text_size(u(12.0))
                .children(each)
                .child(div().ml_auto().pr(u(4.0)).text_size(u(10.0)).text_color(c("faint")).child(t("messages.emoji.pick")))
        });
        let send = div()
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
            .child(ui::icon(SEND, 20.0 / ui::TEXT, c(if can_send { "ink" } else { "dim" })))
            .map(|d| {
                if !can_send {
                    return d.bg(ca("dim2", 0.45));
                }
                d.bg(linear_gradient(135.0, linear_color_stop(c("accent-soft"), 0.0), linear_color_stop(c("accent"), 1.0)))
                    .cursor(pointer())
                    .hover(|s| s.bg(c("accent-soft")))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.send(window, cx);
                        this.focus_box(window, cx);
                    }))
            });
        let field = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_end()
            .rounded(u(3.0))
            .relative()
            .bg(ca("deep", 0.8))
            .shadow(vec![BoxShadow { color: c("deep"), offset: point(px(0.0), px(0.0)), blur_radius: px(4.0), spread_radius: px(0.0), inset: true }])
            // The focus ring lies outside the box (`0 0 0 1px`), so it is a frame of its own, not a shadow under the fill.
            .when(focused && !gone, |d| d.child(div().absolute().top(px(-1.0)).left(px(-1.0)).right(px(-1.0)).bottom(px(-1.0)).rounded(u(4.0)).border_1().border_color(ca("accent", 0.55))))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .my(u(2.0))
                    .py(u(12.0))
                    .pl(u(8.0))
                    .pr(u(4.0))
                    .text_color(c("hi"))
                    .line_height(u(18.0))
                    .map(|d| if self.code { d.font_family(mono()).text_size(u(12.0)) } else { d.text_size(u(14.0)) })
                    .child(Textarea::new(&self.input)),
            )
            .child(send);
        let picking = self.picker.is_some();
        let well = div()
            .flex()
            .flex_none()
            .gap(u(2.0))
            .p(u(2.0))
            .rounded(u(3.0))
            .bg(ca("deep", 0.55))
            .child(well_tool("emoji", t("messages.chat.emoji"), t("messages.chat.emojiTitle"), picking).cursor(pointer()).child(ui::icon(EMOJI, 22.0 / ui::TEXT, c(if picking { "accent-soft" } else { "txt3" }))).on_click(cx.listener(|this, _, window, cx| {
                if !this.close_picker(true, window, cx) {
                    this.open_picker(window, cx);
                }
            })))
            .child(
                well_tool("code", t("messages.chat.code"), t("messages.chat.codeTitle"), self.code)
                    .cursor(pointer())
                    .child(ui::icon(CODE, 22.0 / ui::TEXT, c(if self.code { "accent-soft" } else { "txt3" })))
                    .on_click(cx.listener(|this, _, window, cx| this.switch_mode(!this.code, window, cx))),
            )
            .children(nudge);
        let tall = (window.viewport_size().height / rem(cx) * ui::TEXT - 150.0).clamp(120.0, 300.0);
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .shadow(vec![BoxShadow { color: ca("accent", 0.08), offset: point(px(0.0), px(-1.0)), blur_radius: px(0.0), spread_radius: px(0.0), inset: false }])
            .bg(ca("panel", 0.92))
            .children(reply)
            .children(code_bar)
            .children(suggest)
            .child(div().flex().items_end().gap(u(8.0)).pt(u(6.0)).px(u(6.0)).pb(u(8.0)).child(field).child(well))
            .children(self.picker.as_ref().map(|(p, _)| div().absolute().right(u(6.0)).bottom(relative(1.0)).mb(u(4.0)).w(u(360.0)).max_w(relative(0.97)).h(u(tall)).child(p.clone())))
    }
}

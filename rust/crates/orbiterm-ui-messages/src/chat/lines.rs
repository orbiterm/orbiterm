//! The lines of a conversation: messages, rockets and nudges, day rules, the placeholders while one loads.
use super::*;
use orbiterm_ui::hand::either;
use orbiterm_ui::motion::Shine;

/// A 1 px dashed line the width of its box: dashes of 3 px, 2 px apart, as the page's border draws them.
pub(super) fn dashes() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |b, _, window, _| {
            let rem = window.rem_size();
            let (dash, gap) = (u(3.0).to_pixels(rem), u(2.0).to_pixels(rem));
            let color = ca("dim2", 0.95);
            let mut x = px(0.0);
            while x < b.size.width {
                let w = dash.min(b.size.width - x);
                window.paint_quad(fill(Bounds::new(b.origin + point(x, px(0.0)), size(w, b.size.height)), color));
                x += dash + gap;
            }
        },
    )
    .size_full()
}

/// `.mb-empty`, in the list's own padding.
pub(super) fn said(text: String) -> Div {
    if hand::own() {
        return div().w_full().pl(u(34.0)).pr(u(26.0)).py(u(40.0)).text_size(u(12.0)).line_height(u(18.0)).text_center().text_color(c("txt3")).child(text);
    }
    div().w_full().pl(u(34.0)).pr(u(26.0)).py(u(40.0)).text_size(u(13.0)).line_height(u(18.0)).text_center().text_color(c("dim")).child(text)
}

pub(super) fn day_rule(at: i64, top: f32) -> Div {
    if hand::own() {
        return log::day_rule(at, top);
    }
    let line = || div().h(px(1.0)).bg(ca("dim2", 0.85));
    div().flex().items_center().h(u(18.0)).mt(u(top)).mb(u(6.0)).gap(u(8.0)).text_size(u(10.0)).whitespace_nowrap().text_color(c("dim")).child(line().flex_none().w(relative(0.2))).child(data::day_line(at)).child(line().flex_1())
}

pub(super) fn new_marker(top: f32) -> Div {
    if hand::own() {
        return log::new_marker(top);
    }
    let line = || div().h(px(1.0)).bg(orbiterm_ui::hand::rim(0.5));
    let text = orbiterm_ui::shape::upper(&t("messages.newMessages"));
    div().flex().items_center().gap(u(8.0)).mt(u(top)).mb(u(2.0)).text_size(u(10.0)).line_height(u(18.0)).whitespace_nowrap().text_color(c("accent")).child(line().flex_none().w(relative(0.2))).child(orbiterm_ui::shape::spaced(&text, 0.06)).child(line().flex_1())
}

/// A rocket's line or a nudge's: a round mark, who did it, the time.
pub(super) fn system_row(rocket: bool, mine: bool, at: i64, name: &str, top: f32, shake: (f32, f32), ring: Option<(f32, f32)>, rem: Pixels) -> Div {
    if hand::own() {
        return log::system_row(rocket, mine, at, name, top, shake);
    }
    let key = format!("messages.sys.{}{}", if rocket { "atk" } else { "ndg" }, if mine { ".mine" } else { "" });
    let (hot, amber): (Hsla, Hsla) = (rgb(0xff6a1a).into(), rgb(0xffb020).into());
    let (ground, edge, ink) = match (rocket, mine) {
        (_, true) => (transparent_black(), ca("dim2", 0.95), c("txt3")),
        (true, _) => (hot.opacity(0.14), hot.opacity(0.55), amber),
        _ => (ca("accent-soft", 0.13), ca("accent-soft", 0.4), c("accent-soft")),
    };
    div()
        .flex()
        .items_center()
        .gap(u(10.0))
        .min_w_0()
        .mt(u(top))
        .mb(u(4.0))
        .py(u(2.0))
        .pr(u(6.0))
        .child(
            div()
                .relative()
                .left(u(shake.0 * 0.5))
                .top(u(shake.1 * 0.5))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(u(23.0))
                .rounded_full()
                .border_1()
                .border_color(edge)
                .bg(ground)
                .when_some(ring, |d, k| d.shadow(vec![parts::ring_shadow(k, rem)]))
                .map(|d| if rocket { d.text_size(u(12.0)).line_height(relative(1.0)).child("🚀") } else { d.child(svg().data(NUDGE.as_bytes()).size(u(15.0)).text_color(ink)) }),
        )
        .child(div().min_w_0().text_size(u(13.0)).line_height(u(18.0)).text_color(c(if mine { "txt3" } else { "txt2" })).child(ui::tagged::styled_as(&t(&key), &[("name", name)], c(if mine { "txt2" } else { "hi" }), FontWeight::SEMIBOLD)))
        .child(div().id(SharedString::from(format!("s-{at}"))).flex_none().self_end().text_size(u(10.0)).line_height(u(15.0)).text_color(c("dim")).tooltip(ui::tip(data::full(at))).child(data::clock(at)))
}

/// A faint shape of what is on its way, a light running over it (messages.css `fc-shimmer`).
pub(super) fn shimmer(cx: &App) -> Div {
    let light = Shine { color: ca("accent", 0.097), part: 1.0, apart: 2.0, way: (0.0, 2.0), period: Duration::from_millis(1400), easing: Easing::Linear };
    light.through(div().rounded(u(3.0)).bg(orbiterm_ui::hand::bone(0.07)), cx)
}

/// Three message blocks, while a conversation loads.
fn skeleton(cx: &App) -> AnyElement {
    if hand::own() {
        return log::skeleton();
    }
    let blocks: [(f32, &[f32]); 3] = [(92.0, &[0.64, 0.38]), (70.0, &[0.52]), (84.0, &[0.72, 0.58, 0.3])];
    let block = |(name, lines): (f32, &[f32])| {
        let words = div().flex().flex_col().flex_1().min_w_0().gap(u(8.0)).pt(u(6.0)).child(shimmer(cx).h(u(10.0)).w(u(name)));
        div().flex().w_full().gap(u(9.0)).child(shimmer(cx).flex_none().size(u(23.0))).child(words.children(lines.iter().map(|w| shimmer(cx).h(u(9.0)).w(relative(*w)))))
    };
    div().flex().flex_col().w_full().gap(u(20.0)).pt(u(14.0)).pl(u(14.0)).pr(u(6.0)).children(blocks.into_iter().map(block)).into_any_element()
}

impl ChatPage {
    pub(super) fn read_of(&mut self, key: &str, body: &str, cx: &mut Context<Self>) -> Rc<Read> {
        if let Some(r) = self.reads.get(key).filter(|r| r.is(body)) {
            return r.clone();
        }
        let r = Rc::new(Read::new(body));
        // The page draws again when the code can be coloured.
        for (code, lang) in r.waiting() {
            cx.spawn(async move |this, cx| {
                cx.background_spawn(async move { text::prepare(&code, lang) }).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
        self.reads.insert(key.to_owned(), r.clone());
        r
    }

    pub(super) fn row(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(id) = self.shown.clone() else { return div().into_any_element() };
        let store = self.store.clone();
        let s = store.read(cx);
        let Some(conv) = s.convs.get(&id) else { return if ix == 0 { skeleton(cx) } else { div().into_any_element() } };
        let n = conv.entries.len();
        if ix == 0 {
            return self.first_row(&id, conv.more, conv.older, n == 0 && !conv.loaded, conv.failed, cx);
        }
        if ix > n {
            // Nothing written yet: a line says so, under a rocket or a nudge there may be.
            let none = conv.loaded && conv.entries.iter().all(|e| e.msg().is_none());
            let name = s.friend(&id).map(|f| f.name.clone()).unwrap_or_default();
            return div().pb(u(16.0)).when(none, |d| d.child(said(tp("messages.empty", &[("name", &name)])))).into_any_element();
        }
        let (Some(entry), meta) = (conv.entries.get(ix - 1).cloned(), conv.meta.get(ix - 1).copied().unwrap_or_default()) else { return div().into_any_element() };
        let last_rocket = conv.entries[ix..].iter().all(|e| !matches!(e, Entry::Attack { mine: false, .. })) && matches!(entry, Entry::Attack { mine: false, .. });
        let after_line = ix > 1 && conv.entries[ix - 2].msg().is_none();
        let name = s.name_of(&id);
        let sliding = self.fresh.as_ref().filter(|(k, _)| *k == entry.key()).map(|(_, at)| at.elapsed());
        let still = native::reduce_motion();
        let slide = sliding.filter(|_| !still).map_or(1.0, |t| ease_out(t.as_secs_f32() / SLIDE.as_secs_f32()));
        let mut col = div().flex().flex_col().w_full().pl(u(14.0)).pr(u(6.0));
        // The page's margins between neighbours merge into the larger one; each row here is its own box, so the part of a
        // margin the line above already gave is taken off.
        let mut above = match conv.entries[..ix - 1].last() {
            Some(e) if e.msg().is_none() => 4.0,
            // "Earlier messages" is above the first line.
            None if conv.more => 8.0,
            _ => 0.0,
        };
        let mut merge = |mt: f32, mb: f32| {
            let gap = mt.max(above) - above;
            above = mb;
            gap
        };
        if meta.day {
            col = col.child(day_rule(entry.at(), merge(12.0, 6.0)));
        } else if meta.gap {
            let line = if hand::own() { hand::dashes().into_any_element() } else { dashes().into_any_element() };
            col = col.child(div().h(u(1.0)).mt(u(merge(12.0, 4.0))).mb(u(4.0)).ml(u(either(33.0, log::GUTTER))).child(line));
        }
        if meta.new_marker {
            col = col.child(new_marker(merge(10.0, 2.0)));
        }
        let line = match &entry {
            Entry::Attack { mine, at, .. } | Entry::Nudge { mine, at, .. } => {
                let rocket = matches!(entry, Entry::Attack { .. });
                let shake = sliding.filter(|_| rocket || !mine).and_then(|t| jolt_css(t.checked_sub(Duration::from_millis(120))?)).filter(|_| !still).unwrap_or_default();
                // Reduce Motion: no jolt, one soft ring on the mark instead.
                let ring = sliding.filter(|_| still && (rocket || !mine)).and_then(parts::ring);
                let fresh_top = meta.day || meta.gap || meta.new_marker;
                col = col.child(system_row(rocket, *mine, *at, &name, merge(if after_line && !fresh_top { either(6.0, 0.0) } else { either(14.0, 4.0) }, 4.0), shake, ring, window.rem_size()));
                match hooks(cx).fire_back.filter(|_| last_rocket).and_then(|f| f(&id, cx)) {
                    Some(b) => div().flex().flex_wrap().items_center().mt(u(2.0)).mb(u(10.0)).ml(u(either(33.0, log::GUTTER))).child(b),
                    None => div(),
                }
            }
            Entry::Msg(m) => {
                if meta.head {
                    let top = !(meta.day || meta.gap || meta.new_marker);
                    col = col.child(self.head_row(&id, m, merge(if top { either(16.0, 10.0) } else { 2.0 }, 0.0), cx));
                }
                self.message_row(m, &name, window, cx)
            }
        };
        let led_to = self.flash.as_ref().is_some_and(|(key, _)| *key == entry.key());
        col.child(line.relative().top(u(4.0 * (1.0 - slide))).opacity(slide).when(led_to, |d| d.child(self.to_middle(ix)))).into_any_element()
    }

    pub(super) fn head_row(&self, id: &str, m: &Msg, top: f32, cx: &mut Context<Self>) -> Div {
        let who = self.store.read(cx).who(if m.mine { "me" } else { id }, cx);
        let faint = if m.mine { either(0.72, 1.0) } else { 1.0 };
        let side = either(23.0, 24.0);
        let picture = div().id(SharedString::from(format!("p-{}", m.uuid))).relative().flex_none().size(u(side)).opacity(faint).child(pic(&who, side, cx));
        let picture = if hand::own() { picture.ml(u(8.0)).mr(u(log::GUTTER - 32.0)) } else { picture.mr(u(10.0)) };
        let name = div()
            .id(SharedString::from(format!("n-{}", m.uuid)))
            .relative()
            .min_w_0()
            .opacity(faint)
            .text_size(u(14.0))
            .line_height(u(18.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(presence_color(&who.presence))
            .when(hand::own(), |d| d.text_size(u(12.0)).font_weight(FontWeight::BOLD).text_color(log::writer(m.mine)))
            .hover(|s| if hand::own() { s.text_color(hand::on()) } else { s.underline() })
            .child(one_line(if m.mine && who.short.is_empty() { t("messages.me.short") } else { who.short.clone() }));
        let click = !who.gone;
        div()
            .flex()
            .items_center()
            .min_w_0()
            .mt(u(top))
            .pt(u(either(4.0, 0.0)))
            .child(self.about(picture, &who.id, false, click, cx))
            .child(self.about(name, &who.id, false, click, cx))
            .when(who.admin, |d| d.child(admin_mark(Mark::Small)))
            .child(
                div()
                    .id(SharedString::from(format!("t-{}", m.uuid)))
                    .flex_none()
                    .self_end()
                    .ml(u(6.0))
                    .text_size(u(10.0))
                    .line_height(u(15.0))
                    .text_color(c("dim"))
                    .when(hand::own(), |d| d.self_center().ml(u(8.0)).text_size(u(11.0)).text_color(c("txt3")))
                    .tooltip(ui::tip(data::full(m.at)))
                    .child(data::stamp(m.at)),
            )
    }

    /// The message this one answers: a click goes to it.
    fn quote(&self, key: &str, q: Quote, name: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let uuid = q.uuid.clone().unwrap_or_default();
        let who = if q.who == "me" { t("messages.you") } else { name.to_owned() };
        let text = if q.text.is_empty() { "…".to_owned() } else { q.text.replace('\n', " ") };
        let jump = cx.listener(move |this, _: &ClickEvent, _, cx| this.jump_to(uuid.clone(), 0, cx));
        if hand::own() {
            let quote = log::quoted(who, text).id(SharedString::from(format!("q-{key}"))).self_start().mt(u(2.0)).mb(u(3.0)).cursor(pointer()).hover(|s| s.bg(hand::touch(0.0)));
            return quote.aria_label(t("messages.showThat")).tooltip(ui::tip(t("messages.showThat"))).on_click(jump);
        }
        div()
            .id(SharedString::from(format!("q-{key}")))
            .flex()
            .flex_col()
            .self_start()
            .max_w_full()
            .gap(px(1.0))
            .mt(u(2.0))
            .mb(u(3.0))
            .py(u(2.0))
            .pl(u(8.0))
            .pr(u(10.0))
            .border_l_2()
            .border_color(c("accent"))
            .rounded_r(u(3.0))
            .bg(ca("deep", 0.45))
            .hover(|s| s.bg(ca("deep", 0.7)))
            .text_size(u(12.0))
            .line_height(u(16.0))
            .cursor(pointer())
            .aria_label(t("messages.showThat"))
            .tooltip(ui::tip(t("messages.showThat")))
            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(c("accent-soft")).child(who))
            .child(one_line(text).text_color(c("dim")))
            .on_click(jump)
    }

    pub(super) fn message_row(&mut self, m: &Msg, name: &str, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let key = m.uuid.clone();
        let over = self.over.as_ref() == Some(&key);
        let failed = matches!(m.state, Sent::Failed(_));
        let (words, parts) = if m.sealed {
            (div().italic().text_size(u(14.0)).line_height(u(18.0)).text_color(c("dim")).child(t("messages.sealed")), Vec::new())
        } else {
            let read = self.read_of(&key, &m.body, cx);
            let page = cx.weak_entity();
            let press = Rc::new(move |p: Press, _: &mut Window, cx: &mut App| _ = page.update(cx, |this, cx| this.pressed_code(p, cx)));
            let selected = self.selected.as_ref().filter(|s| s.key == key && !s.is_empty()).map(|s| (s.range(), ui::select::colors(window)));
            body::draw(&read, read.jumbo && m.reply.is_none(), &Shown { key: &key, selected, open: &self.open, copied: self.copied.as_ref().map(|c| c.0.as_str()), press })
        };
        let keep = (self.selected.as_ref().is_some_and(|s| s.key == key)).then(|| (self.parts.clone(), parts.clone()));
        let quote = m.reply.clone().map(|q| self.quote(&key, q, name, cx));
        let note = match &m.state {
            Sent::Failed(code) => Some(t(match code.as_str() {
                "not_friends" => "messages.note.not_friends",
                "too_long" => "messages.note.too_long",
                _ => "messages.note.retry",
            })),
            _ => None,
        };
        let lit = self.flash.as_ref().filter(|(k, _)| *k == key).map_or(0.0, |(_, at)| {
            let p = at.elapsed().as_secs_f32() / FLASH.as_secs_f32();
            if p < 0.3 { 1.0 } else { 1.0 - ease_out((p - 0.3) / 0.7) }
        });
        let retry = m.can_retry().then(|| m.uuid.clone());
        let (own, sending) = (hand::own(), m.state == Sent::Sending);
        let (hover_key, down_key, menu_msg) = (key.clone(), key.clone(), m.clone());
        div().child(
            div()
                .id(SharedString::from(format!("m-{key}")))
                .relative()
                .flex()
                .flex_col()
                .min_w_0()
                .py(u(1.5))
                .pr(u(6.0))
                .pl(u(33.0))
                .rounded(u(3.0))
                .when(over && !own, |d| d.bg(hand::touch(0.07)))
                .when(own, |d| d.py_0().pr(u(8.0)).pl(u(log::Under::inset(m.mine))).children(log::Under { mine: m.mine, at: m.at, over, failed, led_to: lit > 0.5 }.pieces()))
                .when(lit > 0.0 && !own, |d| d.bg(ca("accent", 0.24 * lit)).child(div().absolute().left_0().top_0().bottom_0().w(px(2.0)).bg(ca("accent", lit))))
                .on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                    if *inside {
                        this.over = Some(hover_key.clone());
                    } else if this.over.as_ref() == Some(&hover_key) && !this.on_tools {
                        this.over = None;
                    }
                    cx.notify();
                }))
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| this.message_menu(&menu_msg, ev.position, window, cx)))
                .children(quote)
                .child(
                    words
                        .id("words")
                        .map(|d| if failed { d.text_color(c(either("red-soft", "red"))) } else if m.sealed { d } else if own { d.text_color(c(if sending { "txt3" } else if m.mine && hand::characters() { "txt2" } else { "hi" })) } else { d.text_color(c(if m.mine { "txt3" } else { "txt" })) })
                        .when(sending && !own, |d| d.opacity(0.55))
                        .cursor(if retry.is_some() { pointer() } else { CursorStyle::IBeam })
                        .when(!parts.is_empty(), |d| d.on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, window, cx| this.pressed(&down_key, &parts, ev, window, cx))))
                        .when_some(retry, |d, uuid| {
                            d.on_click(cx.listener(move |this, _, _, cx| {
                                if this.selected.as_ref().is_none_or(Selected::is_empty)
                                    && let Some(id) = &this.shown
                                {
                                    this.store.update(cx, |s, cx| s.retry(id, &uuid, cx));
                                }
                            }))
                        }),
                )
                // Where the text of the selection is on the screen, for the mouse that drags over it.
                .when_some(keep, |d, (slot, parts)| d.child(canvas(move |_, _, _| _ = slot.replace(parts), |_, _, _, _| {}).absolute().size_0()))
                .when(over && !own, |d| d.child(div().absolute().left_0().top(u(3.0)).w(u(29.0)).flex().justify_end().whitespace_nowrap().font_family(ui::sysmono()).text_size(u(9.5)).line_height(u(14.0)).text_color(c("dim")).child(data::gutter(m.at))))
                .when(over, |d| d.children(self.tools(m, cx)))
                .when(sending && own, |d| d.child(div().absolute().right(u(8.0)).bottom_0().text_color(c("txt3")).child("…")))
                .children(note.map(|n| div().text_size(u(either(11.0, 12.0))).line_height(u(either(15.0, 18.0))).text_color(c("red")).child(n))),
        )
    }

    /// Show the rest of a code box, or its code to the clipboard.
    pub(super) fn pressed_code(&mut self, p: Press, cx: &mut Context<Self>) {
        match p {
            Press::Open(key) => _ = self.open.insert(key),
            Press::Copy(key, code) => {
                cx.write_to_clipboard(ClipboardItem::new_string(code));
                let back = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_millis(1500)).await;
                    let _ = this.update(cx, |p, cx| {
                        p.copied = None;
                        cx.notify();
                    });
                });
                self.copied = Some((key, back));
            }
        }
        cx.notify();
    }

    /// A line's tools: reply, copy, copy its code.
    pub(super) fn tools(&self, m: &Msg, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let tool = |id: &'static str, svg: &'static str, label: &str| {
            let label = t(label);
            div()
                .id(id)
                .flex()
                .items_center()
                .justify_center()
                .size(u(24.0))
                .rounded(u(3.0))
                .cursor(pointer())
                .text_color(c(either("txt3", "txt2")))
                .hover(|s| if hand::own() { s.bg(hand::pick(0.0)).text_color(hand::on()) } else { s.bg(ca("accent", 0.2)).text_color(c("hi")) })
                .aria_label(label.clone())
                .tooltip(ui::tip(label))
                .child(parts::drawing(svg, 16.0))
        };
        let mut all = Vec::new();
        if m.can_reply() {
            let m = m.clone();
            all.push(tool("reply", REPLY, "messages.tool.reply").on_click(cx.listener(move |this, _, window, cx| this.start_reply(&m, window, cx))));
        }
        if !m.sealed && !m.body.is_empty() {
            let (body, page) = (m.body.clone(), cx.entity());
            all.push(tool("copy", COPY, "messages.tool.copy").on_click({ let page = page.clone(); move |_, _, cx| copy_text(&body, &page, cx) }));
            if let Some(code) = body::code_of(&m.body) {
                all.push(tool("code", CODE, "messages.tool.copyCode").on_click(move |_, _, cx| copy_code(&code, &page, cx)));
            }
        }
        (!all.is_empty()).then(|| {
            div()
                .id("tools")
                .occlude()
                .absolute()
                .right(u(8.0))
                .flex()
                .map(|d| {
                    if hand::own() {
                        return d.top(u(-27.0)).border_1().as_float().p(px(2.0));
                    }
                    d.top(u(-15.0))
                        .gap(u(2.0))
                        .p(u(4.0))
                        .rounded(u(4.0))
                        .bg(ui::down(c("glass-top"), c("panel")))
                        .shadow(vec![BoxShadow::new(px(0.0), px(10.0), ca("deep", 0.8)).blur_radius(px(32.0))])
                        .child(div().absolute().inset_0().rounded(u(4.0)).border_1().border_color(ca("accent", 0.16)))
                })
                .on_hover(cx.listener(|this, inside: &bool, _, cx| {
                    this.on_tools = *inside;
                    if !inside {
                        this.over = None;
                        cx.notify();
                    }
                }))
                .children(all)
        })
    }

    /// Above the lines: earlier messages, or why there are none.
    pub(super) fn first_row(&self, id: &str, more: bool, older: bool, absent: bool, failed: bool, cx: &mut Context<Self>) -> AnyElement {
        let target = id.to_owned();
        if absent {
            return if failed { div().w_full().pt(u(8.0)).child(said(t("messages.loadFailed"))).into_any_element() } else { skeleton(cx) };
        }
        if !more {
            return div().h(u(8.0)).into_any_element();
        }
        div()
            .w_full()
            .flex()
            .justify_center()
            .pt(u(12.0))
            .pb(u(8.0))
            .pl(u(14.0))
            .pr(u(6.0))
            .child(
                div()
                    .id("earlier")
                    .px(u(12.0))
                    .py(u(3.0))
                    .rounded(u(10.0))
                    .border_1()
                    .border_color(orbiterm_ui::hand::rim(0.3))
                    .text_size(u(11.0))
                    .line_height(u(18.0))
                    .text_color(c("dim"))
                    .cursor(pointer())
                    .when(older, |d| d.opacity(0.6))
                    .when(hand::own(), |d| d.text_size(u(12.0)).text_color(c("sky")).as_key())
                    .hover(|s| if hand::own() { s.as_key_over() } else { s.border_color(c("accent")).text_color(c("hi")) })
                    .aria_label(t("messages.earlierTitle"))
                    .tooltip(ui::tip(t("messages.earlierTitle")))
                    .child(t("messages.earlier"))
                    .on_click(cx.listener(move |this, _, _, cx| this.store.update(cx, |m, cx| m.load_older(&target, cx)))),
            )
            .into_any_element()
    }
}

//! The session log and workers panels, and their rows.
use super::*;

/// `new`: it came while the page was open, and slides in.
pub(super) fn log_line(hub: &crate::hub::Hub, i: usize, e: &Event, new: bool) -> AnyElement {
    let real = e.l.clone().unwrap_or_default();
    let (cat, color, text) = match e.k.as_str() {
        "tool" => {
            let cat = match &e.c {
                Some(orbiterm_engine::view::EventC::Cat(c)) => c.as_str(),
                _ => "",
            };
            let label = if streamer::on() { streamer::call(cat, &real) } else { real };
            let name = e.n.clone().unwrap_or_default();
            let text = if label.is_empty() {
                name
            } else if name.starts_with("mcp__") || name == "Bash" {
                label
            } else {
                format!("{name} · {label}")
            };
            (cat_label(cat), cat_color(cat), text)
        }
        "prompt" => (t("app.log.you"), white(), format!("› {}", shown("title", &real))),
        // Another AI's answer is its own, not Claude's.
        "say" => (if e.s.starts_with("ai:") { t("app.log.reply") } else { "claude".into() }, c("txt2"), shown("reply", &real)),
        "sys" => (t("app.log.system"), c("amber"), shown("reply", &real)),
        _ => (t("app.log.status"), c("accent-soft"), if streamer::on() { made_up_event(e).l.unwrap_or_default() } else { real }),
    };
    // `.ln.state` comes after `.ln.err` in the page: a turn that needs you keeps its own colour.
    let ink = match e.k.as_str() {
        "state" => c("accent-soft"),
        _ if e.err == Some(true) => c("red"),
        "prompt" => white(),
        "say" => c("txt2"),
        "sys" => c("amber"),
        _ => c("txt"),
    };
    let session = e.s.clone();
    let blocks = shape::hand() == Hand::Blocks;
    let line = div()
        .id(("ln", i))
        .flex()
        .items_center()
        .gap(cpx(6.0))
        .w_full()
        .py(cpx(1.0))
        .text_size(em(0.93))
        .font_family(mono())
        .cursor_pointer()
        .text_selectable(true)
        .when(e.k == "prompt", |d| {
            d.bg(match shape::hand() {
                Hand::Usual => ca("accent", 0.09),
                Hand::Characters => ca("amber", 0.15),
                Hand::Blocks => ca("magenta", 0.14),
            })
        })
        .hover(|s| s.bg(hand::touch(0.07)))
        .on_click(move |_, window, cx| crate::pages::open_chat(&session, window, cx))
        .child(one_line(fmt::time(e.t)).flex_none().w(cpx(if blocks { 56.0 } else { 58.0 })).text_color(c("dim2")))
        .map(|d| {
            let who = who(hub, &e.s, e.a.is_some()).flex_none();
            let kind = one_line(hand::bracketed(&cat)).flex_none().font_weight(FontWeight::BOLD).text_color(color);
            if blocks { d.child(kind.w(cpx(66.0))).child(who.w(cpx(76.0))) } else { d.child(who.w(cpx(82.0))).child(kind.w(cpx(50.0))) }
        })
        .child(one_line(text).flex_1().text_color(ink).when(e.k == "prompt", |d| d.font_weight(FontWeight::SEMIBOLD)).when(e.k == "say", |d| d.italic()))
        // Without a result its column is empty, the gap before it stays.
        .child(if e.k == "tool" { result(e) } else { div().into_any_element() });
    if !new {
        return line.into_any_element();
    }
    let come = Animation::new(Duration::from_millis(350)).with_easing(ui::ease::ease_out);
    // The show hands out its lines four times a second, some at once: each comes in from its own moment on, one after the other.
    let since = party::is_show(&e.s).then_some(e.t);
    line.with_animation(("enter", e.t.to_bits()), come, move |line, k| {
        let k = since.map_or(k, |t| k.max(ui::ease::ease_out(((now_ms() - t) / 350.0).clamp(0.0, 1.0) as f32)));
        if k < 1.0 { line.relative().top(cpx(6.0 * (1.0 - k))).opacity(k) } else { line }
    })
    .into_any_element()
}

/// How a call ended, or its ring while it runs; after a quarter of an hour nobody will say.
fn result(e: &Event) -> AnyElement {
    let Some(ok) = e.ok else {
        if now_ms() - e.t > 15.0 * 60_000.0 {
            return one_line("·").text_color(c("dim")).into_any_element();
        }
        let ring = |k: f32| div().text_color(ca("accent-soft", k)).child("◌").into_any_element();
        return ui::motion::blinking(Duration::from_millis(800), 1.0, ring).into_any_element();
    };
    let mut text = if ok { "✓".to_owned() } else { "✗".to_owned() };
    if let Some(d) = e.d {
        text += &format!(" {}", fmt::duration(d));
    }
    if let Some(m) = e.m.as_deref().filter(|m| !m.is_empty()) {
        text += &format!(" · {}", made_meta(m));
    }
    one_line(text).text_color(c(if ok { "green" } else { "red" })).into_any_element()
}

/// `.wk .prog`: a bar of 3 px; a running worker's light sweeps along it, a finished one's is full.
pub(super) fn progress(running: bool) -> Div {
    let characters = shape::hand() == Hand::Characters;
    let track = div().relative().mt(cpx(if characters { 4.0 } else { 3.0 })).h(cpx(if characters { 6.0 } else { 3.0 })).overflow_hidden();
    let track = if characters { track.children(hand::rest_of_bar()) } else { track.bg(ca("violet", 0.12)) };
    if !running {
        return track.child(div().relative().size_full().bg(ca("green", if characters { 0.55 } else { 0.45 })));
    }
    track.child(ui::motion::crossing(c("violet"), 0.35, Duration::from_millis(1400)))
}

impl Home {
    pub(super) fn log(&mut self, cx: &mut Context<Self>) -> (AnyElement, AnyElement) {
        let from = self.cleared("p-log", cx).map_or(0.0, |c| c.at);
        let hub = self.hub.read(cx);
        let lines: Vec<usize> = hub.log.iter().enumerate().filter(|(_, e)| e.t >= from).map(|(i, _)| i).collect();
        let n = lines.len();
        if self.log_old.is_none() && !hub.log.is_empty() {
            self.log_old = Some(hub.log.iter().map(|e| e.t).fold(0.0, f64::max));
        }
        let old = self.log_old.unwrap_or(f64::INFINITY);
        // Scrolled up, by the wheel or the bar, it stays where it is; back near its end it follows again.
        let log = self.log.0.borrow().base_handle.clone();
        let (at, end) = (log.offset().y, -log.max_offset().y);
        if std::mem::replace(&mut self.log_at, at) != at {
            self.follow = at - cpx(14.0) <= end;
        }
        let seen = (n, lines.last().and_then(|i| hub.log.get(*i)).map_or(0, |e| e.t.to_bits()), end);
        if std::mem::replace(&mut self.log_seen, seen) != seen && n > 0 && self.follow {
            self.log.scroll_to_item(n - 1, ScrollStrategy::Bottom);
        }
        let hub = self.hub.clone();
        let rows = uniform_list("log-lines", n, move |range, _, cx| {
            let hub = hub.read(cx);
            // Scrolled away and back, a line doesn't come in again.
            let new = |e: &Event| e.t > old && now_ms() - e.t < 2_000.0;
            range.filter_map(|i| hub.log.get(*lines.get(i)?).map(|e| log_line(hub, i, e, new(e)))).collect::<Vec<_>>()
        })
        .track_scroll(&self.log)
        .scroll_bar(orbiterm_ui::scroll::thin())
        // Inside the list, as the page has it: the lines go up to the header and down to the frame.
        .px(cpx(8.0))
        .py(cpx(5.0))
        .size_full();
        let body = div().size_full().relative().children(crate::companion::mark("scroll:log")).child(rows);
        let live = if from > 0.0 { tp("app.log.m.liveSince", &[("since", &since(from))]) } else { t("app.log.m.live") };
        (meta(live), body.into_any_element())
    }

    pub(super) fn workers(&self, s: &StateView, cx: &mut Context<Self>) -> (AnyElement, AnyElement) {
        let from = self.cleared("p-workers", cx).map(|c| c.at);
        let mut all: Vec<_> = s.sessions.iter().flat_map(|s| s.agents.iter().map(move |a| (a, s))).filter(|(a, _)| from.is_none_or(|f| a.last_ts >= f)).collect();
        all.sort_by(|(a, _), (b, _)| b.running.cmp(&a.running).then(b.last_ts.total_cmp(&a.last_ts)));
        let running = all.iter().filter(|(a, _)| a.running).count();
        if all.is_empty() {
            let text = from.map_or_else(|| t("app.workers.empty"), |f| tp("app.workers.cleared", &[("since", &since(f))]));
            return (meta(t("app.workers.default")), nothing(text));
        }
        let range = from.map_or_else(|| t("app.workers.range.15"), since);
        let head = tp("app.workers.meta", &[("running", &running.to_string()), ("count", &all.len().to_string()), ("range", &range)]);
        let rows = all.into_iter().take(12).enumerate().map(|(i, (a, s))| {
            let name = session_shown(&s.name);
            let kind: Vec<&str> = [a.kind.as_str(), name.as_str()].into_iter().filter(|x| !x.is_empty()).collect();
            let (mut text, mut colors) = (String::new(), Vec::new());
            if let Some(p) = a.pending.first().or(a.last.as_ref()) {
                let label = if streamer::on() { streamer::call(&p.c, &p.l) } else { p.l.clone() };
                text = format!("▸ {}", p.n);
                colors.push((0..text.len(), HighlightStyle::color(cat_color(&p.c))));
                text += &format!(" {} · ", fmt::clip(&label, 50));
            }
            text += &tp("app.workers.l2", &[("tools", &a.tools.to_string()), ("cost", &fmt::usd(a.cost))]);
            if a.errors > 0 {
                let from = text.len() + " · ".len();
                text += &format!(" · {}", tp("app.workers.err", &[("n", &a.errors.to_string())]));
                colors.push((from..text.len(), HighlightStyle::color(c("red"))));
            }
            let line = StyledText::new(text).with_highlights(colors);
            let row = boxed(div(), c(if a.running { "violet" } else { "txt3" }))
                .id(("worker", i))
                .pt(cpx(4.0))
                .pb(cpx(5.0))
                .cursor_pointer()
                .text_selectable(true)
                .hover(|s| s.bg(hand::touch(0.07)))
                .on_click(self.open_row(a.sid.clone()))
                .child(
                    div()
                        .flex()
                        .gap(cpx(6.0))
                        // Where both don't fit, the themes with a hand of their own cut the kind before the name.
                        .child(one_line(shown("agent", &a.desc)).when(hand::own(), |d| d.flex_1().flex_basis(em(5.0)).min_w(em(if shape::hand() == Hand::Blocks { 3.5 } else { 5.0 }))).font_weight(FontWeight::BOLD).text_color(c(if a.running { "hi" } else { "dim" })))
                        .child(one_line(kind.join(" · ")).when(!hand::own(), |d| d.flex_none()).text_color(c("violet")).text_size(em(0.86)))
                        .child(div().flex_none().ml_auto().text_color(c("accent-soft")).child(if a.running { fmt::clock(now_ms() - a.first_ts) } else { format!("✓ {}", fmt::ago(a.last_ts)) })),
                )
                .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(line).text_color(c("dim")).text_size(em(0.88)))
                .child(progress(a.running));
            entering(format!("{}:{}", a.sid, a.id), ca("accent", 0.0), row)
        });
        (meta(head), list("workers").children(rows).into_any_element())
    }
}

//! The live cards of the chats panel: one for each running session.

use super::*;
use crate::home::panels::cat_color;

impl ChatsView {
    // ---------- the live cards ----------

    pub(super) fn card(&self, s: &SessionView, clash: Option<&Vec<String>>, cx: &Context<Self>) -> AnyElement {
        let hub = self.hub.read(cx);
        let folded = self.collapsed.contains(&s.id);
        let stripe = stripe(&s.status);
        let waiting = s.status == "waiting";
        let ending = self.ending.contains(&s.id);
        // Its terminal is open in a tab, not only running behind.
        let shown = s.tab.as_deref().and_then(|name| hub.shell(name)).is_some_and(|t| t.shown);
        let open = s.id.clone();
        let row = hub.list.rows.iter().find(|r| r.id == s.id || r.sid.as_ref() == Some(&s.id)).cloned();
        let row_fav = row.as_ref().is_some_and(|r| r.fav);
        let card_label = format!(
            "{}, {}, {}{}",
            if s.title.is_empty() { &s.name } else { &s.title },
            view::ai_full(&s.tool),
            view::status_word(&s.status).unwrap_or_else(|| t("chats.st.ended")),
            if row_fav { format!(", {}", t("chats.card.fav")) } else { String::new() }
        );
        let rename = row.as_ref().and_then(|r| self.rename_field(&r.id, true, cx));
        let id = SharedString::from(format!("card-{}", s.id));
        let trade = shape::hand() == Hand::Blocks;
        let soft = shape::current().soft_lines || hand::own();
        let card = div()
            .id(id.clone())
            .aria_label(card_label)
            .relative()
            .flex_none()
            .map(|d| if trade { d.group("card").px(cpx(9.0)).py(cpx(8.0)) } else { d.pl(cpx(10.0)).pr(cpx(8.0)).pt(cpx(7.0)).pb(cpx(6.0)) })
            .border_1()
            .bg(if trade { stripe.opacity(0.09) } else { ui::glass() })
            .when(shown, |d| {
                let ring = BoxShadow::new(cpx(0.0), cpx(0.0), ca("accent", 0.55)).spread_radius(cpx(1.0)).inset();
                d.shadow(vec![ring, BoxShadow::new(cpx(0.0), cpx(0.0), ca("accent", 0.25)).blur_radius(cpx(16.0))])
            })
            .when(s.status == "ended", |d| d.opacity(0.55))
            .when(ending, |d| d.opacity(0.35))
            .cursor_pointer()
            .text_selectable(true)
            .on_hover(self.watch_over(id.clone(), cx))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(ChatsEvent::Open { id: open.clone(), fork: false })))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                if let Some(row) = row.clone() {
                    this.row_menu(row, true, ev.position, window, cx);
                }
            }))
            // `.card.st-waiting`: `alarm 1s`, the frame's glow breathes.
            .when(waiting, |d| d.child(crate::home::panels::alarm()))
            .map(|d| {
                if trade {
                    return d.child(self.trade(s, hub, clash, shown, row_fav, cx));
                }
                let edge = div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(cpx(if soft { 2.0 } else { 3.0 }))
                    .bg(stripe)
                    .when(!soft, |d| d.shadow(vec![BoxShadow::new(px(0.0), px(0.0), stripe).blur_radius(cpx(10.0))]));
                d.child(edge)
                    .child(self.card_head(s, shown, row_fav, cx))
                    .when(!folded, |d| d.children(self.card_body(s, hub, self.changes_chip(s, cx))).children(self.flags(s, clash, cx)))
            })
            .children(rename)
            .children(self.ring(&Stop::Card(s.id.clone()), px(0.0), 2.0))
            .when(ending, |d| d.child(div().absolute().inset_0().cursor_default().block_mouse_except_scroll()));
        // `.card:hover`: the border lights and the card moves 2 px to the right.
        let (rest, lit) = match shape::hand() {
            Hand::Usual => (shape::frame(), c("accent-soft")),
            Hand::Characters => (ui::hair(), ui::line()),
            Hand::Blocks => (stripe.opacity(0.6), stripe),
        };
        let line = if waiting && !trade { c("warn") } else { rest };
        let over = self.over(&id);
        let far = if hand::own() { 0.0 } else { 2.0 };
        let card = card.border_color(if over && (trade || !waiting) { lit } else { line }).transition(if ending { ui::motion::ms(200).only(&[Fading::Opacity]) } else { ui::motion::ms(300).only(&[Fading::Border]) });
        let new = if waiting { 1.0 } else { self.arrived(&s.id) };
        ui::motion::toward((ElementId::from(id), "over"), if over { 1.0 } else { 0.0 }, Duration::from_millis(200), move |k| moves::card_in(card.left(cpx(far * k)), new))
        .into_any_element()
    }

    /// Its two lights, its name, whether it is a favourite, where it runs and how it stands. `shown`: its terminal is open in a tab.
    fn card_head(&self, s: &SessionView, shown: bool, fav: bool, cx: &Context<Self>) -> Div {
        let waiting = s.status == "waiting";
        let ink = if s.status == "ended" { c("dim") } else { stripe(&s.status) };
        let status = t(&format!("app.status.{}", s.status));
        let pill = if s.status == "ended" { status } else { format!("{status} {}", fmt::clock(Hub::since(s))) };
        let kind = self.place(s, shown);
        div()
            .flex()
            .items_center()
            .gap(cpx(6.0))
            .child(self.lights(s, cx))
            .child(one_line(s.name.clone()).min_w(em(6.0 * digit(cx))).text_color(c("hi")).font_weight(FontWeight::BOLD))
            .when(fav, |d| d.child(self.star()))
            .when(!kind.is_empty(), |d| {
                let place = one_line(kind).ml(cpx(2.0)).px(cpx(4.0)).text_color(c("violet")).text_size(em(0.8));
                d.child(if hand::own() { place.font_weight(FontWeight::BOLD) } else { place.border_1().border_color(ca("violet", 0.45)) })
            })
            .child(
                div()
                    .flex_none()
                    .ml_auto()
                    .text_size(em(0.84))
                    .map(|d| if hand::own() { d.font_weight(FontWeight::BOLD).text_color(ink) } else { d.px(cpx(5.0)).border_1() })
                    .map(|d| if hand::own() { d } else if waiting { d.border_color(c("warn")).bg(c("warn")).text_color(shape::badge_ink()) } else { d.border_color(ink).text_color(ink) })
                    .child(shape::spaced(&pill, 0.05)),
            )
    }

    /// Where it runs, when that is worth telling.
    pub(super) fn place(&self, s: &SessionView, shown: bool) -> String {
        let kind = [
            (!s.kind.is_empty() && s.kind != "interactive").then(|| s.kind.clone()),
            match s.host.as_deref() {
                _ if shown => Some(t("app.card.window")),
                Some("app") => Some(t("app.card.inApp")),
                Some("term") => Some(tp("app.card.ext", &[("tty", &s.tty.as_deref().map_or_else(|| t("chats.term.label"), |t| t.replace("/dev/", "")))])),
                _ => None,
            },
        ];
        kind.into_iter().flatten().collect::<Vec<_>>().join(" · ")
    }

    /// Its star.
    pub(super) fn star(&self) -> Stateful<Div> {
        let name = t("chats.card.fav.title");
        div().id("fav").aria_label(name.clone()).flex_none().ml(em(0.35)).tooltip(ui::tip(name)).child(icon(icons::STAR_FILL, 0.85, c("amber")))
    }

    /// Its two lights: one ends it, one folds the card.
    pub(super) fn lights(&self, s: &SessionView, cx: &Context<Self>) -> Div {
        let folded = self.collapsed.contains(&s.id);
        // A light shows its sign while the pointer is over either; the two themes have the sign alone.
        let light = |id: &'static str, color: u32, sign: &'static str, tip: String| {
            let light = div().id(id).flex().justify_center().cursor_pointer().tooltip(ui::tip(tip));
            if hand::own() {
                return light.child(hand::sign(if id == "end" { "x" } else if folded { "+" } else { "-" }, c(if id == "end" { "red" } else { "amber" })));
            }
            light
                .size(cpx(11.0))
                .rounded_full()
                .bg(rgb(color))
                .shadow(vec![BoxShadow::new(px(0.0), px(0.0), black().opacity(0.35)).spread_radius(cpx(0.5)).inset()])
                .child(
                    div()
                        .text_color(black().opacity(0.62))
                        .text_size(cpx(9.0))
                        .line_height(cpx(11.0))
                        .font_weight(FontWeight::BOLD)
                        .invisible()
                        .group_hover("lights", |s| s.visible())
                        .child(sign),
                )
        };
        let (close, fold) = (s.id.clone(), s.id.clone());
        div()
            .group("lights")
            .flex()
            .flex_none()
            .gap(cpx(6.0))
            .mr(cpx(2.0))
            .child(light("end", 0xff5f57, "×", t(if s.status == "ended" { "app.card.removeTitle" } else { "app.card.endTitle" })).on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(ChatsEvent::EndSession(close.clone()));
            })))
            .child(light("fold", 0xfebc2e, if folded { "+" } else { "–" }, t(if folded { "app.card.expand" } else { "app.card.collapse" })).on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_card(&fold, cx);
            })))
    }

    /// The changes this chat's repo has, as Source Control counts them: the files it wrote (else all of them), their lines; a press
    /// opens that repo there (git.js `gchip`).
    pub(super) fn changes_chip(&self, s: &SessionView, cx: &Context<Self>) -> Option<AnyElement> {
        let scm = self.scm.read(cx);
        let repo = scm.repos.iter().find(|r| r.sessions.iter().any(|x| x.id == s.id))?;
        if repo.files.is_empty() {
            return None;
        }
        let mine: Vec<_> = repo.files.iter().filter(|f| f.editors.iter().any(|e| *e == s.id)).collect();
        let list: Vec<_> = if mine.is_empty() { repo.files.iter().collect() } else { mine };
        let (add, del) = list.iter().fold((0, 0), |(a, d), f| (a + f.add.unwrap_or(0), d + f.del.unwrap_or(0)));
        let count = list.iter().map(|f| f.path.as_str()).collect::<HashSet<_>>().len();
        let root = repo.root.clone();
        Some(
            div()
                .id(SharedString::from(format!("changes-{}", s.id)))
                .flex()
                .items_center()
                .gap(cpx(6.0))
                .mt(cpx(4.0))
                .px(cpx(7.0))
                .py(cpx(2.0))
                .border_1()
                .border_color(hand::rim(0.25))
                .rounded(cpx(5.0))
                .text_color(c("dim"))
                .text_size(em(0.86))
                .whitespace_nowrap()
                .cursor_pointer()
                .hover(|d| d.border_color(c("accent")).text_color(c("txt")))
                .tooltip(ui::tip(tp("git.chip.open", &[("name", &repo.name)])))
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    git::open_repo(&root, window, cx);
                })
                .child(icon(icons::SOURCE_CONTROL, 0.9, c("accent")))
                .child(repo.name.clone())
                .child(div().text_color(c("txt")).child(tp("git.chip.files", &[("count", &count.to_string())])))
                .child(div().text_color(c("green")).child(format!("+{add}")))
                .child(div().text_color(c("red")).child(format!("\u{2212}{del}")))
                .into_any_element(),
        )
    }

    pub(super) fn card_body(&self, s: &SessionView, hub: &Hub, chip: Option<AnyElement>) -> Vec<AnyElement> {
        let mut body = vec![self.title_line(s).mt(cpx(4.0)).into_any_element(), self.path_line(s).into_any_element()];
        body.extend(chip);
        body.extend([
            self.action_line(s).mt(cpx(4.0)).into_any_element(),
            self.context_line(s).mt(cpx(5.0)).into_any_element(),
            self.figures(s).mt(cpx(4.0)).into_any_element(),
            bars(&s.spark, hub.hue(&s.id)).h(cpx(20.0)).mt(cpx(5.0)).into_any_element(),
        ]);
        body.extend(self.agents_line(s).map(IntoElement::into_any_element));
        body
    }

    /// What it is about.
    pub(super) fn title_line(&self, s: &SessionView) -> Stateful<Div> {
        let title = [&s.title, &s.last_prompt].into_iter().find(|x| !x.is_empty()).cloned().unwrap_or_else(|| "—".into());
        one_line(title).id("title").text_color(c("title")).when(!s.last_prompt.is_empty(), |d| d.tooltip(ui::tip(s.last_prompt.clone())))
    }

    /// Its folder and its branch.
    pub(super) fn path_line(&self, s: &SessionView) -> Div {
        let branch = if s.branch.is_empty() { s.wt.as_ref().map_or("", |w| w.branch.as_str()) } else { &s.branch };
        let path = if branch.is_empty() { s.cwd.clone() } else { format!("{}  ⎇ {branch}", s.cwd) };
        one_line(path).text_color(c("dim")).text_size(em(0.88))
    }

    /// How full its context is.
    pub(super) fn context_line(&self, s: &SessionView) -> Div {
        let full = if s.ctx_max > 0.0 { (s.ctx as f64 / s.ctx_max).min(1.0) } else { 0.0 };
        let color = c(if full < 0.5 { "accent" } else if full < 0.8 { "amber" } else { "red" });
        let text = if s.ctx_max > 0.0 { format!("{} / {}", fmt::tokens(s.ctx as f64), fmt::tokens(s.ctx_max)) } else { fmt::tokens(s.ctx as f64) };
        let grown = ui::motion::toward(SharedString::from(format!("ctx-{}", s.id)), full as f32, Duration::from_millis(800), move |full| {
            hand::bar(full, color, hand::Rail(10.0, 7.0)).unwrap_or_else(|| div().h_full().w(relative(full)).bg(color).into_any_element())
        });
        let bar = div().flex_1().map(|d| match shape::hand() {
            Hand::Usual => d.h(cpx(5.0)).bg(white().opacity(0.07)),
            Hand::Characters => d.h(cpx(8.0)),
            Hand::Blocks => d.h(cpx(7.0)),
        });
        div().flex().items_center().gap(cpx(6.0)).text_color(c("dim")).text_size(em(0.88)).child(t("app.card.ctx")).child(bar.child(grown)).child(text)
    }

    /// Its model, how often it used what, how much memory it has, and what it cost.
    pub(super) fn figures(&self, s: &SessionView) -> Div {
        let number = |key: &str, n: String, color: Hsla| {
            div().flex().flex_none().child(format!("{} ", t(key))).child(div().text_color(color).font_weight(FontWeight::SEMIBOLD).child(n))
        };
        let model = [s.model.as_str(), s.effort.as_str()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ");
        let memory = s.mem_tree.unwrap_or(0);
        // Its money stands at the end; first, where a card is a trade.
        let first = shape::hand() == Hand::Blocks;
        let cost = || div().font_weight(FontWeight::BOLD).child(fmt::usd(s.cost));
        let paid = s.tool.is_empty() || s.tool == "Claude Code";
        div()
            .flex()
            .flex_wrap()
            .gap_x(cpx(if first { 9.0 } else { 10.0 }))
            .gap_y(cpx(1.0))
            .text_color(c("dim"))
            .text_size(em(0.88))
            .when(paid && first, |d| d.child(cost().text_color(c("green"))))
            .child(model)
            .child(number("app.card.tools", s.tools.to_string(), c("txt")))
            .child(number("app.card.web", s.web.to_string(), c("txt")))
            .child(number("app.card.err", s.errors.to_string(), c(if s.errors > 0 { "red" } else { "txt" })))
            .when(memory >= 2 << 30, |d| {
                let list: Vec<String> = s.mem_top.iter().flatten().map(|(name, bytes)| format!("{name} {}", fmt::bytes(*bytes))).collect();
                let tip = if list.is_empty() { t("app.mem.title") } else { tp("app.mem.title.top", &[("list", &list.join(" · "))]) };
                d.child(number("app.card.mem", fmt::bytes(memory), c("amber")).id("mem").tooltip(ui::tip(tip)))
            })
            .when(paid && !first, |d| d.child(cost().ml_auto().text_color(c("accent-soft"))))
    }

    /// Its subagents, when it has any.
    pub(super) fn agents_line(&self, s: &SessionView) -> Option<Div> {
        let text = || tp("app.card.agents", &[("running", &s.agents_running.to_string()), ("count", &s.agents.len().to_string())]);
        (!s.agents.is_empty()).then(|| one_line(text()).text_color(c("violet")).text_size(em(0.88)))
    }

    /// Its warnings (`.flags`), when it has any.
    pub(super) fn flags(&self, s: &SessionView, clash: Option<&Vec<String>>, cx: &App) -> Option<AnyElement> {
        if s.flags.is_empty() && clash.is_none() {
            return None;
        }
        let same = clash.map(|files| {
            let tip = tp("app.card.sameFile.tip", &[("list", &files.join(" · "))]);
            let same = div().id("same-file");
            let same = if hand::own() { same.text_color(c("red")) } else { same.px(cpx(5.0)).bg(c("red")).text_color(white()) };
            same.font_weight(FontWeight::BOLD).text_size(em(0.82)).tooltip(ui::tip(tip)).child(t("app.card.sameFile"))
        });
        let flag = |f: &String| {
            let text = match f.as_str() {
                "loop?" => t("app.flag.loop"),
                "slow tool" => t("app.flag.slow"),
                "ctx 80%+" => t("app.flag.ctx"),
                other => other.to_owned(),
            };
            if hand::own() {
                return div().text_color(c("amber")).font_weight(FontWeight::BOLD).text_size(em(0.82)).child(text).into_any_element();
            }
            ui::motion::blinking(Duration::from_millis(1200), 1.0, move |k| {
                ui::faded(div(), c("amber"), c("ink"), c("panel"), k).px(cpx(5.0)).font_weight(FontWeight::BOLD).text_size(em(0.82)).child(text).into_any_element()
            })
            .into_any_element()
        };
        // The browsers set the flags into a line of the card's own letters, which can hang lower than the smaller ones.
        let texts = cx.text_system();
        let font = texts.resolve_font(&gpui::font(ui::mono()));
        let below = |size: Pixels| {
            let (up, down, line) = (texts.ascent(font, size).round(), (-texts.descent(font, size)).round(), (size * 1.35).floor());
            line - up - ((line - up - down) / 2.0).floor()
        };
        let lower = (below(self.fs) - below(self.fs * 0.82)).max(px(0.0));
        Some(div().flex().flex_wrap().gap(cpx(4.0)).mt(cpx(4.0)).mb(lower).children(s.flags.iter().map(flag)).children(same).into_any_element())
    }

    /// What it does now, in one line.
    pub(super) fn action_line(&self, s: &SessionView) -> Div {
        let dim = c("dim");
        let pending = s.pending.first().or_else(|| s.agents.iter().find_map(|a| a.pending.first()));
        match s.status.as_str() {
            "waiting" => {
                let what = s.waiting_for.as_deref().filter(|w| !w.is_empty()).map_or_else(|| t("app.act.waiting"), waiting_text);
                ui::runs(vec![(format!("⚠ {what}"), c("red"))])
            }
            _ if pending.is_some() => {
                let p = pending.expect("checked");
                ui::runs(vec![(format!("▸ {}", p.n), cat_color(&p.c)), (p.l.clone(), c("txt")), (fmt::duration(now_ms() - p.t), dim)])
            }
            "busy" => {
                let mut parts = vec![(t("app.act.thinking"), c("accent"))];
                if let Some(last) = s.last.as_ref() {
                    parts.push((tp("app.act.last", &[("n", &last.n), ("what", &fmt::clip(&last.l, 36))]), dim));
                }
                ui::runs(parts)
            }
            "idle" => {
                let mut parts = vec![(t("app.act.finished"), c("amber"))];
                if s.turn_ms > 0.0 {
                    parts.push((tp("app.act.lastTurn", &[("dur", &fmt::duration(s.turn_ms))]), dim));
                }
                ui::runs(parts)
            }
            _ => ui::runs(vec![(tp("app.act.ended", &[("ago", &fmt::ago(s.last_ts))]), dim)]),
        }
    }
}

/// A worktree's "+12 −3" in its two colours; other words as they are.
pub(super) fn changes(text: &str) -> Div {
    let two = text.split_once(' ').and_then(|(a, r)| Some((a.strip_prefix('+')?, r.strip_prefix(['−', '-'])?)));
    match two.filter(|(a, r)| [a, r].iter().all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))) {
        Some((a, r)) => div().flex().gap(em(0.6)).child(div().text_color(c("accent-soft")).child(format!("+{a}"))).child(div().text_color(c("red-soft")).child(format!("−{r}"))),
        None => one_line(text.to_owned()),
    }
}

/// The colour of a card's edge.
pub(super) fn stripe(status: &str) -> Hsla {
    c(match status {
        "busy" => "accent",
        "idle" => "cyan",
        "waiting" => "warn",
        _ => "dim2",
    })
}

/// css's `ch` in the interface's bold font: how wide a "0" is, in em.
fn digit(cx: &App) -> f32 {
    let system = cx.text_system();
    let bold = Font { weight: FontWeight::BOLD, ..font(ui::mono()) };
    system.ch_advance(system.resolve_font(&bold), px(100.0)).map_or(0.6, |w| f32::from(w) / 100.0)
}

/// A row of bars, one for each value, the tallest as high as the room.
pub fn bars(values: &[i64], color: Hsla) -> Div {
    // `sparkBars`: a 120 x 20 drawing, each bar 1.1 units short of its place and 0.4 in; an empty one is a faint 0.7.
    let max = values.iter().copied().max().unwrap_or(1).max(1) as f32;
    let share = |units: f32| relative(units / (120.0 / values.len().max(1) as f32));
    div().flex().w_full().children(values.iter().map(|v| {
        let (h, fill) = if *v > 0 { ((*v as f32 / max * 19.0).max(1.5), color) } else { (0.7, white().opacity(0.09)) };
        let cell = 120.0 / values.len().max(1) as f32;
        div().relative().flex_1().h_full().child(div().absolute().bottom_0().left(share(0.4)).w(share(cell - 1.1)).h(cpx(h)).map(|d| if hand::own() && *v > 0 { d.child(hand::small_column(fill)) } else { d.bg(fill) }))
    }))
}

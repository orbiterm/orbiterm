//! The cards at the top: yours, the one to add a friend, the requests and the shelf of those waiting.
use super::*;
use orbiterm_ui::ease::{bezier, ease_out};

/// A request's height.
const REQUEST: f32 = 162.0;

fn request_width(incoming: bool) -> f32 {
    if incoming { 300.0 } else { 260.0 }
}

/// The headband's light (`.hb`'s drop-shadow, whose 10 px are the deviation in WebKit): round its plate and the cloth at both sides of it.
fn band_light(color: Hsla) -> [Div; 3] {
    [(4.0, 20.0, 32.0, 22.0), (36.0, 10.0, 88.0, 42.0), (124.0, 20.0, 32.0, 26.0)]
        .map(|(x, y, w, h)| div().absolute().left(relative(x / 160.0)).top(relative(y / 64.0)).w(relative(w / 160.0)).h(relative(h / 64.0)).shadow(vec![shade(color.opacity(0.45), 0.0, 18.0, 0.0)]))
}

/// The ring round a request that just came, `p` of the way through its one pulse.
fn fresh_light(p: f32) -> Vec<BoxShadow> {
    if hand::own() {
        return vec![shade(c("accent"), 0.0, 0.0, 1.0)];
    }
    vec![shade(ca("accent", 0.35 * p), 0.0, 34.0 * p, 0.0), shade(ca("accent", 0.5 - 0.34 * p), 0.0, 0.0, 5.0 * p), shade(ca("accent", 0.9), 0.0, 0.0, 1.0)]
}

impl FriendsPage {
    /// You, as the server's answer says; until it is there (or when it fails) the saved name and tag stand.
    fn me_who(&self, cx: &App) -> crate::data::Who {
        let mut who = self.store.read(cx).who("me", cx);
        if who.presence.is_empty() {
            who.presence = "offline".into();
        }
        if who.short.is_empty() {
            if let Some(o) = Online::global(cx) {
                let st = &o.read(cx).state;
                who.short = st.hacker_name.clone().unwrap_or_default();
                who.tag = st.tag.unwrap_or(0);
                who.handle = format!("{}{}", who.short, data::tag4(who.tag));
            }
        }
        who
    }

    pub(super) fn me_card(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let who = self.me_who(cx);
        let x = Online::global(cx).and_then(|o| o.read(cx).state.xp.clone());
        let hooks = hooks(cx);
        let badges = hooks.badges.as_ref().and_then(|f| f(cx));
        let shown = badges.as_ref().and_then(|b| b.shown.clone()).and_then(|(id, tier)| hooks.badge.as_ref().map(|f| f(&id, tier, 24.0 / ui::TEXT, cx)));
        let shield = hooks.shield.as_ref().and_then(|f| f(cx));
        let level = x.as_ref().map_or(0, |x| x.level);
        let color = rank_color(level);
        let on = !matches!(who.presence.as_str(), "offline" | "invisible");
        let narrow = self.width <= 560.0;
        let stat = |value: String, label: &str| {
            div()
                .flex()
                .flex_col()
                .items_end()
                .gap(u(2.0))
                .child(div().font_family(orbiterm_ui::sysmono()).font_weight(either(FontWeight::SEMIBOLD, FontWeight::BOLD)).text_size(u(16.0)).line_height(u(20.0)).text_color(either(c("hi"), c("sky"))).child(value))
                .child(spaced(&upper(&t(label)), either(0.07, 0.0)).font_weight(either(FontWeight::SEMIBOLD, FontWeight::NORMAL)).text_size(u(10.5)).line_height(u(12.0)).text_color(c("txt3")))
        };
        div()
            .id("me")
            .group("me")
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(u(18.0))
            .h(u(108.0))
            .px(u(22.0))
            .overflow_hidden()
            .rounded(u(12.0))
            .border_1()
            .border_color(hand::rim(0.24))
            .bg(hand::well(0.12))
            .relative()
            .cursor(pointer())
            .text_selectable(true)
            .transition(ui::motion::ms(150).only(&[Fading::Border, Fading::Background]).calm())
            .hover(|s| if hand::own() { s.border_color(hand::on()) } else { s.border_color(ca("accent", 0.55)).bg(ca("accent", 0.05)) })
            .aria_label(t("cloud.me.cardTip"))
            .tooltip(ui::tip(t("cloud.me.cardTip")))
            .on_click(cx.listener(|this, _, _, cx| this.profile("me", cx)))
            .when(!hand::own(), |d| d.child(div().absolute().top_0().left_0().w(u(520.0)).h(u(160.0)).child(radial((0.0, 0.0), Far::Parts(1.0, 1.0), vec![(0.0, ca("accent", 0.16)), (0.7, ca("accent", 0.0))], 11.0))))
            .child(match (who.avatar.as_deref(), level > 0) {
                (None, true) => match ui::headband::headband(level, cx) {
                    Some(band) => div().relative().flex_none().w(u(84.0)).h(u(84.0 * 0.4)).children(band_light(color)).child(img(band).relative().size_full()),
                    None => portrait(None, &who.short, level, 68.0, if on { Ring::On } else { Ring::Off }, cx),
                },
                (avatar, _) => portrait(avatar, &who.short, level, 68.0, if on { Ring::On } else { Ring::Off }, cx),
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap(u(5.0))
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(u(8.0))
                            .min_w_0()
                            .child(one_line(who.short.clone()).font_weight(either(FontWeight::SEMIBOLD, FontWeight::BOLD)).text_size(u(either(19.0, 17.0))).line_height(u(24.0)).text_color(either(c("hi"), hand::on())))
                            .child(div().flex_none().when(!hand::own(), |d| d.italic().font_weight(FontWeight::MEDIUM)).text_size(u(either(15.0, 14.0))).text_color(c("txt3")).child(data::tag4(who.tag)))
                            .children(shown.map(|b| div().flex_none().ml(u(6.0)).mr(u(4.0)).child(b)))
                            .children(level_and_rank(level, 12.5).into_iter().next()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(u(6.0))
                            .text_size(u(12.5))
                            .line_height(u(18.0))
                            .text_color(c("txt3"))
                            .child(dot(&who.presence, 7.0, c("panel")))
                            .child(one_line(if level > 0 { format!("{} · {}", capital(&person::presence_label(&who.presence, false)), xp::rank(level).name()) } else { capital(&person::presence_label(&who.presence, false)) }))
                            .children(shield),
                    )
                    .children(x.as_ref().map(|x| {
                        let share = (xp::pct(x) / 100.0).clamp(0.0, 1.0) as f32;
                        div().mt(u(4.0)).w(u(260.0)).max_w_full().h(u(either(4.0, 8.0))).overflow_hidden().rounded(u(2.0)).bg(color.opacity(0.14)).child(div().h_full().w(relative(share)).rounded(u(2.0)).bg(color).shadow(vec![shade(color.opacity(0.6), 0.0, 6.0, 0.0)]))
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(u(if self.width <= 860.0 { 18.0 } else { 30.0 }))
                    .when(!narrow, |d| d.children(x.as_ref().map(|x| stat(xp::dur(x.today), "cloud.me.today"))).children(x.as_ref().map(|x| stat(xp::hours(x.total), "cloud.me.total"))))
                    .when(badges.as_ref().is_some_and(|b| b.medal), |d| {
                        d.child(
                            div()
                                .id("medal")
                                .map(|d| match hand::own() {
                                    true => d.text_color(hand::on()),
                                    false => d.px(u(9.0)).py(u(4.0)).rounded(u(4.0)).bg(linear_gradient(180.0, linear_color_stop(rgb(0xffe08a), 0.0), linear_color_stop(rgb(0xffb627), 1.0))).text_color(rgb(0x2a1a00)),
                                })
                                .font_weight(FontWeight::BLACK)
                                .text_size(u(10.0))
                                .tooltip(ui::tip(t("cloud.me.medalTip")))
                                .child(spaced(&format!("★ {}", t("cloud.me.medal")), 0.1)),
                        )
                    })
                    .when(!narrow, |d| d.children(badges.as_ref().map(|b| stat(b.earned.to_string(), "cloud.me.badges"))))
                    .child(act("me-go", None, t("cloud.friends.profile"), Look::Plain, 30.0).group_hover("me", |s| s.border_color(hand::rim(0.7)).bg(hand::touch(0.1)).text_color(either(c("hi"), hand::on()))).child(drawing(ONWARD, 15.0).mr(u(-3.0))).on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.profile("me", cx);
                    }))),
            )
    }

    pub(super) fn add_card(&self, lonely: bool, window: &Window, cx: &mut Context<Self>) -> Div {
        let value = self.add.read(cx).value().trim().to_owned();
        let ready = HANDLE.is_match(&value);
        // The card lights up with its field in focus, with no friends yet, and when a search finds none (cloud.js `.fr-addc.focus`).
        let focused = self.add.read(cx).focus_handle(cx).is_focused(window);
        let active = focused || lonely;
        let handle = self.me_who(cx).handle;
        let copy = handle.clone();
        let line = |icon: Option<&'static str>, col: &'static str, text: AnyElement| div().flex().items_center().gap(u(7.0)).min_w_0().text_color(c(col)).children(icon.map(|i| ui::icon(i, 14.0 / ui::TEXT, c(col)))).child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(text));
        let note = match &self.said {
            Some(Said::Asked(h)) => Some(line(Some(CHECK), "green", rich(&t("cloud.friends.addSent"), &[("handle", h)], c("green"), FontWeight::SEMIBOLD).into_any_element())),
            Some(Said::Friends(h)) => Some(line(Some(CHECK), "green", tp("leaderboard.nowFriends", &[("handle", h)]).into_any_element())),
            Some(Said::Error(e)) => Some(line(None, "red", e.clone().into_any_element())),
            None if ready => Some(line(Some(CHECK), "txt3", t("cloud.friends.addReady").into_any_element())),
            None => value.strip_suffix('#').filter(|n| !n.is_empty()).map(|n| line(None, "txt3", rich(&t("cloud.friends.addNeedTag"), &[("name", n)], c("txt2"), FontWeight::SEMIBOLD).into_any_element())),
        };
        let word = t("cloud.friends.sendRequest");
        let go = if ready && !self.sending {
            act("add-send", None, word, Look::Main, 34.0).on_click(cx.listener(|this, _, window, cx| this.send(window, cx)))
        } else {
            act_off("add-send", None, word, Look::Main, 34.0, ui::mix(c("panel"), c("accent"), 0.06))
        };
        div()
            .flex()
            .flex_col()
            .justify_center()
            .gap(u(10.0))
            .h(u(108.0))
            .px(u(16.0))
            .rounded(u(12.0))
            .border_1()
            .map(|d| match hand::own() {
                true => d.border_color(if active { hand::on() } else { ui::hair() }),
                false => d.border_color(if active { c("accent") } else { ca("accent", 0.38) }).bg(ca("accent", 0.06)),
            })
            .transition(ui::motion::ms(150).calm())
            .when(active && !hand::own(), |d| d.shadow(vec![shade(ca("accent", 0.18), 0.0, 30.0, 0.0), shade(ca("accent", 0.14), 0.0, 0.0, 3.0)]))
            .map(|d| if self.width <= 1180.0 { d.w_full() } else { d.flex_none().w(u(600.0)) })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(8.0))
                    .min_w_0()
                    .child(ui::icon(ADD_PERSON, 16.0 / ui::TEXT, either(c("accent-soft"), c("amber"))))
                    .child(div().flex_none().font_weight(either(FontWeight::SEMIBOLD, FontWeight::BOLD)).text_size(u(13.5)).text_color(either(c("hi"), c("amber"))).child(t("cloud.friends.addTitle")))
                    .child(
                        div().flex().items_center().gap(u(7.0)).min_w_0().ml_auto().text_size(u(12.0)).text_color(c("txt3")).child(div().flex_none().child(t("cloud.friends.yours"))).child(
                            div()
                                .id("copy-mine")
                                .flex()
                                .items_center()
                                .gap(u(5.0))
                                .min_w_0()
                                .h(u(either(22.0, 24.0)))
                                .px(u(8.0))
                                .rounded(u(6.0))
                                .border_1()
                                .border_color(hand::rim(0.28))
                                .bg(hand::well(0.2))
                                .font_family(orbiterm_ui::sysmono())
                                .font_weight(either(FontWeight::MEDIUM, FontWeight::NORMAL))
                                .line_height(relative(1.0))
                                .text_color(either(c("txt2"), c("sky")))
                                .as_key()
                                .cursor(pointer())
                                .hover(|s| s.border_color(hand::rim(0.6)).text_color(c("hi")).as_key_over())
                                .aria_label(t("cloud.friends.copyTip"))
                                .tooltip(ui::tip(t("cloud.friends.copyTip")))
                                .child(drawing(COPY_NAME, 12.0))
                                .child(one_line(handle))
                                .on_click(move |_, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                                    ui::layer::toast(tp("cloud.friends.copied", &[("text", &copy)]), cx);
                                }),
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(u(8.0))
                    .child(add_field(&self.add, active, 34.0))
                    .child(go),
            )
            .children(note.map(|n| n.mt(u(-2.0)).text_size(u(12.0)).line_height(u(17.0))))
    }

    fn request_card(&self, r: &Request, incoming: bool, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let (going, fresh) = {
            let s = self.store.read(cx);
            (s.answering.contains(&r.id), s.fresh.contains(&r.id))
        };
        let p = &r.who;
        let color = if incoming { "accent" } else { "amber" };
        let name = |s: String| one_line(s).font_weight(either(FontWeight::SEMIBOLD, FontWeight::BOLD)).text_size(u(13.5)).line_height(u(18.0)).text_color(c("hi"));
        let head = div()
            .flex()
            .gap(u(12.0))
            .min_w_0()
            .child(portrait(p.avatar.as_deref(), &p.name, p.level, if incoming { 48.0 } else { 44.0 }, if incoming { Ring::Off } else { Ring::Waiting }, cx))
            .child(
                div()
                    .id("who")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap(u(4.0))
                    .min_w_0()
                    .tooltip(ui::tip(t("cloud.friends.clickProfile")))
                    .child(div().flex().items_center().gap(u(6.0)).min_w_0().child(name(p.name.clone())).child(name_tag(data::tag4(p.tag))).when(incoming && p.admin, |d| d.child(admin_mark(Mark::Row))))
                    .child(div().flex().items_center().gap(u(6.0)).min_w_0().children(level_and_rank(p.level, 12.5))),
            )
            .when(incoming, |d| {
                d.child(div().flex_none().font_family(orbiterm_ui::sysmono()).font_weight(FontWeight::MEDIUM).text_size(u(11.5)).line_height(relative(1.0)).text_color(c("txt3")).child(if fresh {
                    let new = div().flex().items_center().font_family(sans()).font_weight(FontWeight::BOLD);
                    let new = if hand::own() { new.text_color(c("amber")).text_size(u(11.0)) } else { new.h(u(18.0)).px(u(6.0)).rounded(u(9.0)).bg(c("accent")).text_color(c("ink")).text_size(u(10.0)) };
                    new.child(spaced(&t("cloud.friends.new"), 0.05))
                } else {
                    div().child(data::request_when(r.at))
                }))
            });
        let button = |id: &'static str, icon, label: &str, look, yes: bool, cx: &mut Context<Self>| {
            // `.sm`, the one button of a request you sent.
            let small = |b: Stateful<Div>| if incoming { b } else { b.rounded(u(6.0)).text_size(u(12.5)) };
            if going {
                return small(act_off(id, icon, t(label), look, 32.0, c("panel")).flex_1());
            }
            let b = small(act(id, icon, t(label), look, 32.0).flex_1());
            let id = r.id.clone();
            b.on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.answer(&id, yes, cx);
            }))
        };
        let buttons = div().flex().gap(u(8.0)).mt_auto();
        let (line, buttons) = if incoming {
            let mutual = r.mutual.as_ref().map(|(n, people)| {
                if *n == 0 {
                    return div().id("mutual").text_color(c("txt3")).child(t("cloud.friends.mutualNone"));
                }
                let known: Vec<Option<Friend>> = people.iter().map(|m| self.store.read(cx).friend(&m.id).cloned()).collect();
                let names: Vec<String> = people.iter().zip(&known).map(|(m, f)| f.as_ref().and_then(|f| f.nick.clone()).unwrap_or_else(|| m.name.clone())).collect();
                let faces: Vec<Div> = people
                    .iter()
                    .zip(&known)
                    .enumerate()
                    .map(|(i, (m, f))| {
                        let url = m.avatar.as_deref().or(f.as_ref().and_then(|f| f.avatar.as_deref()));
                        div()
                            .relative()
                            .flex_none()
                            .when(i > 0, |d| d.ml(u(either(-5.0, -1.0))))
                            .child(initial(url, &m.name, f.as_ref().map_or(m.level, |f| f.level), 18.0, 9.0, cx))
                            .child(if hand::own() { div().absolute().inset_0().border_1().border_color(ui::line()) } else { div().absolute().inset(u(-2.0)).rounded_full().border(u(2.0)).border_color(rgb(0x180e07)) })
                    })
                    .collect();
                let d = div().id("mutual").flex().items_center().gap(u(7.0)).min_w_0().text_color(c("txt2")).child(div().flex().flex_none().children(faces)).child(one_line(tp("cloud.friends.mutual", &[("count", &n.to_string())])));
                if names.is_empty() { d } else { d.tooltip(ui::tip(names.join(", "))) }
            });
            let row = buttons.child(button("accept", Some(CHECK), "cloud.friends.accept", Look::Main, true, cx)).child(button("decline", None, "cloud.friends.decline", Look::Plain, false, cx));
            (mutual.map(|m| m.text_size(u(12.5)).line_height(u(18.0)).into_any_element()), row)
        } else {
            let chip = div()
                .flex()
                .flex_none()
                .items_center()
                .gap(u(5.0))
                .h(u(20.0))
                .when(!hand::own(), |d| d.px(u(7.0)).rounded(u(5.0)).border_1().border_color(ca("amber", 0.4)).bg(ca("amber", 0.1)).font_weight(FontWeight::SEMIBOLD))
                .text_color(c("amber"))
                .text_size(u(11.5))
                .whitespace_nowrap()
                .child(ui::icon(CLOCK, either(12.0, 16.0) / ui::TEXT, c("amber")))
                .child(tp("cloud.friends.waitingChip", &[("when", &data::age_short(r.at))]));
            (Some(div().flex().child(chip).into_any_element()), buttons.child(button("cancel", None, "cloud.friends.cancelRequest", Look::Plain, false, cx)))
        };
        let person = p.id.clone();
        let card = div()
            .id(SharedString::from(format!("rq-{}", r.id)))
            .relative()
            .flex()
            .flex_none()
            .flex_col()
            .gap(u(12.0))
            .w(u(request_width(incoming)))
            .h(u(REQUEST))
            .p(u(14.0))
            .rounded(u(10.0))
            .border_1()
            .border_color(ca(color, if incoming { 0.55 } else { 0.45 }))
            .cursor(pointer())
            .map(|d| if hand::own() {
                let ground = if hand::blocks() { ca("accent", 0.07) } else { transparent_black() };
                if incoming { d.border_color(c("accent")).bg(ground) } else { d.border_dashed().border_color(ui::line()).bg(ground) }
            } else if incoming {
                // .17, .06 at 60 %, .04: what the first part has more lies over the second.
                d.bg(linear_gradient(100.0, linear_color_stop(ca("accent", 0.06), 0.6), linear_color_stop(ca("accent", 0.04), 1.0)))
                    .shadow(vec![shade(ca("accent", 0.1), 8.0, 30.0, 0.0), shade(ca("accent", 0.06), 0.0, 0.0, 1.0)])
                    .child(div().absolute().inset_0().rounded(u(9.0)).bg(linear_gradient(100.0, linear_color_stop(ca("accent", 0.117), 0.0), linear_color_stop(ca("accent", 0.0), 0.6))))
            } else {
                d.border_dashed().bg(ca("amber", 0.035))
            })
            .hover(move |s| s.border_color(either(ca(color, if incoming { 0.85 } else { 0.75 }), hand::on())))
            .when(fresh, |d| d.shadow(fresh_light(1.0)))
            .aria_label(if incoming { tp("cloud.friends.wantsYou", &[("handle", &p.handle())]) } else { p.handle() })
            .when(!going, |d| d.on_click(cx.listener(move |this, _, _, cx| this.profile(&person, cx))))
            .child(head)
            .children(line)
            .child(buttons);
        let card = self.placed(if incoming { Card::In(r.id.clone()) } else { Card::Out(r.id.clone()) }, card, window);
        let still = crate::native::reduce_motion();
        if going {
            // Answered: it goes, and comes back if the server says no.
            return if still { card.opacity(0.5).into_any_element() } else { card.with_animation(SharedString::from(format!("go-{}", r.id)), Animation::new(Duration::from_millis(180)).with_easing(ease_out), |d, p| d.opacity(1.0 - p)).into_any_element() };
        }
        if !fresh || still {
            return card.into_any_element();
        }
        card.with_animation(SharedString::from(format!("in-{}", r.id)), Animation::new(Duration::from_millis(700)), |d, p| {
            let come = bezier(0.22, 1.0, 0.36, 1.0, (p * 700.0 / 240.0).min(1.0));
            d.opacity(come).top(u(-6.0 * (1.0 - come))).shadow(fresh_light(ease_out(((p * 700.0 - 100.0) / 600.0).max(0.0))))
        })
        .into_any_element()
    }

    /// The requests: yours to answer first, then the ones you sent, side by side.
    pub(super) fn shelf(&self, window: &Window, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let (inc, out) = {
            let s = self.store.read(cx);
            (s.incoming.clone(), s.outgoing.clone())
        };
        if inc.is_empty() && out.is_empty() {
            return None;
        }
        let (rem, view) = (window.rem_size(), self.shelf.bounds().size.width);
        let view = if view > px(0.0) { view } else { window.viewport_size().width };
        // Where the list's cards begin: the shelf's edge, then behind the first list and the line between the two.
        let mut start = 8.0;
        let mut row = div().id("requests").track_scroll(&self.shelf).flex().flex_none().mt(u(16.0)).mx(u(-8.0)).pt(u(6.0)).px(u(8.0)).pb(u(8.0)).overflow_x_scroll().scroll_bar(orbiterm_ui::scroll::thin());
        row.style().restrict_scroll_to_axis = Some(true);
        let mut both = [(inc, true), (out, false)].into_iter().filter(|l| !l.0.is_empty()).peekable();
        while let Some((list, incoming)) = both.next() {
            let (title, col, count) = if incoming { ("cloud.friends.requestsTitle", "accent-pale", "accent-soft") } else { ("cloud.friends.waitingTitle", "amber", "dim") };
            let step = request_width(incoming) + 12.0;
            let seen = seen(self.shelf.offset().x, u(start).to_pixels(rem), view, u(step).to_pixels(rem), list.len());
            let card = |(i, r): (usize, &Request)| {
                if seen.contains(&i) {
                    return self.request_card(r, incoming, window, cx);
                }
                let card = if incoming { Card::In(r.id.clone()) } else { Card::Out(r.id.clone()) };
                self.unseen(card, div().flex_none().w(u(request_width(incoming))).h(u(REQUEST)), window).into_any_element()
            };
            let cards: Vec<AnyElement> = list.iter().enumerate().map(card).collect();
            start += step * list.len() as f32 + 13.0;
            row = row.child(div().flex().flex_none().flex_col().gap(u(8.0)).child(section(&t(title), list.len().to_string(), c(col), c(count), !incoming)).child(div().flex().gap(u(12.0)).children(cards)));
            if both.peek().is_some() {
                row = row.child(div().flex_none().w(px(1.0)).my(u(6.0)).mx(u(12.0)).bg(hand::rim(0.18)));
            }
        }
        Some(row)
    }
}

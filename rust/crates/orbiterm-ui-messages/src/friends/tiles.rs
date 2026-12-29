//! The grid of friends: a tile, the header with the search, the columns.
use super::*;

/// Keeps a field to its longest, as the page's `maxlength` does.
pub(super) fn shorten(input: &Entity<InputState>, max: usize, window: &mut Window, cx: &mut App) {
    let v = input.read(cx).value();
    if v.encode_utf16().count() > max {
        let v = cut(&v, max);
        input.update(cx, |i, cx| {
            let end = v.len();
            i.set_value(v, window, cx);
            i.set_selected_range(end..end, cx);
        });
    }
}

pub(super) fn field(input: &Entity<InputState>, on: bool, height: f32) -> Div {
    field_of(input, on, height, 13.0, FontWeight::NORMAL)
}

/// The "add a friend" field: `.mn-add input`, 15 px, bold once something is typed (the placeholder is regular).
pub(super) fn add_field(input: &Entity<InputState>, on: bool, height: f32, typed: bool) -> Div {
    field_of(input, on, height, 15.0, if typed { FontWeight::BOLD } else { FontWeight::NORMAL })
}

/// `.mn-add input`: the page's colours, 0.06em between its letters, a placeholder in dim2.
pub(super) fn add_style() -> InputEditorStyle {
    InputEditorStyle { foreground: c("hi"), muted_foreground: c("dim2"), background: black().opacity(0.004), border: black().opacity(0.004), caret: c("accent"), letter_spacing: 0.06, placeholder_weight: Some(FontWeight::NORMAL), ..InputEditorStyle::default() }
}

fn field_of(input: &Entity<InputState>, on: bool, height: f32, size: f32, weight: FontWeight) -> Div {
    let state = input.clone();
    div()
        // Its padding and its icon put the cursor in it too.
        .on_mouse_up(MouseButton::Left, move |_, window, cx| state.read(cx).focus_handle(cx).focus(window, cx))
        .cursor_text()
        .relative()
        .flex()
        .flex_1()
        .items_center()
        .gap(u(9.0))
        .min_w_0()
        .h(u(height))
        .pl(u(11.0))
        .pr(u(8.0))
        .rounded(u(8.0))
        .border_1()
        .border_color(ca("accent", if on { 0.8 } else { 0.24 }))
        .bg(black().opacity(if on { 0.42 } else { 0.34 }))
        .when(on, |d| d.shadow(vec![BoxShadow { color: ca("accent", 0.14), offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(3.0), inset: false }]))
        .font_family(sans())
        .text_size(u(size))
        .font_weight(weight)
        .text_color(c("hi"))
        .child(div().flex_1().min_w_0().child(Input::new(input)))
}

/// "FRIENDS 12"
pub(super) fn section(title: &str, count: String, col: Hsla, count_col: Hsla) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(u(8.0))
        .h(u(26.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(u(11.0))
        .text_color(col)
        .child(spaced(&upper(title), 0.07, u(11.0)))
        .child(div().font_family(mono()).text_color(count_col).child(count))
}

/// Cards of the friends' own size while they load, so nothing jumps when they come.
pub(super) fn skeleton(grid: Div) -> Div {
    let bone = |w: f32, h: f32| div().w(relative(w)).h(u(h)).rounded(u(4.0)).bg(ca("accent", 0.1));
    let widths = [(0.64, 0.40, 0.56), (0.52, 0.48, 0.62), (0.72, 0.36, 0.50), (0.58, 0.44, 0.66), (0.46, 0.52, 0.54)];
    grid.mt(u(66.0)).children((0..10).map(|i| {
        let (a, b, d) = widths[i % 5];
        div()
            .flex()
            .gap(u(12.0))
            .h(u(84.0))
            .p(u(12.0))
            .rounded(u(10.0))
            .border_1()
            .border_color(ca("accent", 0.12))
            .bg(black().opacity(0.16))
            .child(div().flex_none().size(u(44.0)).rounded(u(7.0)).bg(ca("accent", 0.1)))
            .child(div().flex().flex_col().flex_1().gap(u(7.0)).pt(u(2.0)).child(bone(a, 13.0)).child(bone(d, 11.0)).child(bone(b, 11.0)))
    }))
}

impl FriendsPage {
    /// The line under a friend's name: the newest of a nudge, a rocket and a message, else how they are.
    pub(super) fn sub(&self, f: &Friend) -> Div {
        let msg = f.last.as_ref().map_or(0, |l| l.at);
        let rocket = f.atk_last.map_or(0, |a| a.1);
        let nudge = f.nudge.last.map_or(0, |n| n.1);
        let base = div().flex().items_center().gap(u(4.0)).min_w_0().text_size(u(12.5)).line_height(u(17.0)).text_color(c("txt2"));
        let bright = |d: Div, on: bool| if on { d.text_color(c("hi")).font_weight(FontWeight::SEMIBOLD) } else { d };
        let line = |key: &str, at: i64| one_line(format!("{} · {}", t(key), data::age_short(at)));
        if let Some((mine, at)) = f.nudge.last.filter(|_| nudge > msg && nudge > rocket) {
            let col = if f.nudge.unread > 0 { "accent-soft" } else { "txt2" };
            return bright(base, f.nudge.unread > 0).text_color(c(col)).child(ui::icon(NUDGE, 12.0 / ui::TEXT, c(col))).child(line(if mine { "cloud.friends.nudgeMine" } else { "cloud.friends.nudgeTheirs" }, at));
        }
        if let Some((mine, at)) = f.atk_last.filter(|_| rocket > msg) {
            return bright(base, f.atk_unseen > 0).text_color(c("accent-soft")).child(div().flex_none().child("🚀")).child(line(if mine { "cloud.friends.rocketMine" } else { "cloud.friends.rocketTheirs" }, at));
        }
        if let Some(l) = &f.last {
            return bright(base, f.unread > 0).when(l.mine, |d| d.child(div().flex_none().text_color(c("txt3")).child(t("cloud.friends.you").trim_end().to_owned()))).child(one_line(orbiterm_cloud::social::preview(&l.body, l.sealed)));
        }
        if f.on() {
            let label = capital(&person::presence_label(f.seen(), f.afk));
            return base.when(f.seen() == "online", |d| d.text_color(c("green"))).child(one_line(if f.level > 0 { format!("{label} · {}", xp::rank(f.level).name()) } else { label }));
        }
        let quiet = f.days.iter().rposition(|d| *d > 0).map(|i| f.days.len() - 1 - i);
        base.text_color(c("txt3")).child(one_line(capital(&match quiet {
            Some(0) => t("cloud.friends.activeToday"),
            Some(1) => t("cloud.friends.activeYesterday"),
            Some(n) => tp("cloud.friends.activeDays", &[("count", &n.to_string())]),
            None => person::presence_label("offline", false),
        })))
    }

    pub(super) fn tile(&self, i: usize, f: &Friend, query: &str, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = f.on();
        let joined = self.store.read(cx).joined.contains_key(&f.id);
        let hooks = hooks(cx);
        let [name, tag] = match &f.nick {
            Some(nick) => marked(nick, " ", &f.handle(), query),
            None => marked(&f.name, "", &data::tag4(f.tag), query),
        };
        let hover = if f.nick.is_some() { format!("{} · {}", f.handle(), t("cloud.friends.clickProfile")) } else { t("cloud.friends.clickProfile") };
        let count = f.unread_all();
        let badge = f.badge.as_ref().and_then(|(id, tier)| hooks.badge.as_ref().map(|b| b(id, *tier, 18.0 / ui::TEXT, cx)));
        let id = |s: &str| SharedString::from(format!("{s}-{}", f.id));
        let small = |name: &'static str, svg: &'static str, label: &str| {
            div()
                .id(name)
                .flex()
                .items_center()
                .justify_center()
                .size(u(26.0))
                .rounded(u(4.0))
                .border_1()
                .border_color(ca("accent", 0.35))
                .bg(c("bg"))
                .cursor(pointer())
                .hover(|s| s.border_color(c("accent")).bg(c("panel")))
                .aria_label(t(label))
                .tooltip(ui::tip(t(label)))
                .child(ui::icon(svg, 15.0 / ui::TEXT, c("txt")))
        };
        let strike = hooks.strike.as_ref().and_then(|s| s(&f.id, (12.0, 12.0, 44.0), cx));
        let (a, b, m, p) = (f.id.clone(), f.id.clone(), f.id.clone(), f.id.clone());
        let fire = (f.fire > 0).then_some(if f.fire >= 2 { 0x82beff } else { 0xff8008 });
        let tile = div()
            .id(id("fr"))
            .group("tile")
            .relative()
            .flex()
            .gap(u(12.0))
            .min_w_0()
            .h(u(84.0))
            .p(u(12.0))
            .rounded(u(10.0))
            .border_1()
            .cursor(pointer())
            .map(|d| if on { d.border_color(ca("green", 0.45)).bg(linear_gradient(160.0, linear_color_stop(ca("green", 0.08), 0.0), linear_color_stop(black().opacity(0.16), 0.6))) } else { d.border_color(ca("accent", 0.12)).bg(black().opacity(0.16)) })
            .when_some(fire, |d, col| {
                let col: Hsla = rgb(col).into();
                // The glow lies under the whole card: only its edge is to show.
                d.border_color(col.opacity(0.85)).bg(c("panel")).shadow(vec![BoxShadow { color: col.opacity(0.4), offset: point(px(0.0), px(0.0)), blur_radius: px(10.0), spread_radius: px(0.0), inset: false }])
            })
            .when(joined, |d| d.border_color(c("accent")).bg(ca("accent", 0.3)))
            .hover(move |s| {
                let s = s.border_color(ca("accent", 0.55));
                // A see-through ground would show the whole glow behind the card.
                if fire.is_some() { s } else { s.bg(ca("accent", 0.08)) }
            })
            .aria_label(format!("{}, {}", f.label(), person::presence_label(f.seen(), f.afk)))
            .tooltip(ui::tip(match f.fire {
                0 => hover,
                1 => format!("{} · {hover}", t("leaderboard.fire.onFire")),
                _ => format!("{} · {hover}", t("leaderboard.fire.hottest")),
            }))
            .children(hooks.tongues.as_ref().filter(|_| f.fire > 0).map(|t| div().absolute().inset_0().rounded(u(10.0)).overflow_hidden().child(t(f.fire, i as u32))))
            .child(
                portrait(f.avatar.as_deref(), &f.name, f.level, 44.0, if on { Ring::On } else { Ring::Off }, cx)
                    .child(div().absolute().right(u(-5.5)).bottom(u(-5.5)).p(u(2.5)).rounded_full().bg(c("panel")).child(dot(f.seen(), 9.0, c("panel")))),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap(u(3.0))
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(u(5.0))
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .line_height(u(18.0))
                            .child(div().min_w_0().overflow_hidden().text_ellipsis().font_weight(FontWeight::SEMIBOLD).text_size(u(13.5)).text_color(c("hi")).child(name))
                            .child(div().map(|mut d| {
                                d.style().flex_shrink = Some(4.0);
                                d
                            }).min_w_0().overflow_hidden().text_ellipsis().italic().font_weight(FontWeight::MEDIUM).text_size(u(12.5)).text_color(c("txt3")).child(tag))
                            .when(f.admin, |d| d.child(admin_mark(Mark::Row)))
                            .children(badge.map(|b| div().flex_none().child(b)))
                            .when(f.fire >= 2, |d| d.child(div().id("five").flex_none().px(u(5.0)).rounded(u(3.0)).border_1().border_color(rgba(0x96c8fff2)).bg(rgba(0x040a24d1)).text_color(white()).font_family(sans()).font_weight(FontWeight::EXTRA_BOLD).text_size(u(10.0)).line_height(u(14.0)).tooltip(ui::tip(t("leaderboard.fire.fiveDays"))).child("5🔥")))
                            .when(count > 0, |d| d.child(div().ml_auto().pl(u(4.0)).flex_none().child(count_chip(count)))),
                    )
                    .child(self.sub(f))
                    .child(
                        div().flex().items_center().gap(u(8.0)).mt_auto().min_w_0().children(level_and_rank(f.level, 11.5)).child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap(u(10.0))
                                .ml_auto()
                                .font_family(mono())
                                .text_size(u(11.0))
                                .line_height(relative(1.0))
                                .text_color(c("txt3"))
                                .children(f.last24.filter(|s| *s > 0).map(|s| {
                                    div()
                                        .id("last24")
                                        .flex()
                                        .items_center()
                                        .gap(u(3.0))
                                        .tooltip(ui::tip(t("cloud.friends.last24")))
                                        .child(div().font_weight(FontWeight::SEMIBOLD).text_size(u(11.5)).text_color(c("hi")).child(xp::dur(s)))
                                        .child(div().font_family(sans()).font_weight(FontWeight::SEMIBOLD).text_size(u(9.5)).text_color(c("dim")).child(upper(&t("cloud.friends.h24"))))
                                }))
                                .children(f.last.as_ref().map(|l| data::day_month(l.at))),
                        ),
                    ),
            )
            .child(
                div()
                    .id("buttons")
                    .absolute()
                    .right(u(9.0))
                    .bottom(u(8.0))
                    .flex()
                    .gap(u(5.0))
                    .when(!hooks.locking.is_some_and(|on| on(&f.id, cx)), |d| d.invisible().group_hover("tile", |s| s.visible()))
                    // A click between them is not one on the card.
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .children(hooks.attack.as_ref().map(|h| h(&f.id, cx)))
                    .child(small("profile", icons::PERSON, "cloud.friends.profile").on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.profile(&a, cx);
                    })))
                    .child(small("chat", BUBBLE, "cloud.friends.messageTip").on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.chat(&b, cx);
                    }))),
            )
            .when_some(strike, |d, s| d.left(u(s.shake.0)).top(u(s.shake.1)).child(div().absolute().inset_0().rounded(u(10.0)).overflow_hidden().child(s.over)))
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| if ev.click_count() >= 2 { this.chat(&p, cx) } else { this.profile(&p, cx) }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| this.open_menu(&m, ev.position, window, cx)));
        self.placed(Card::Friend(f.id.clone()), tile, window)
    }

    /// The friends' own header: how many, all or online, and the search.
    pub(super) fn head(&self, by_text: usize, total: usize, online: usize, searching: bool, window: &Window, cx: &mut Context<Self>) -> Div {
        let active = self.search.read(cx).focus_handle(cx).is_focused(window);
        let count = if searching { tp("cloud.friends.ofCount", &[("n", &by_text.to_string()), ("total", &total.to_string())]) } else { total.to_string() };
        let seg = |id: &'static str, key: &str, n: usize, value: bool, cx: &mut Context<Self>| {
            let on = self.online == value;
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(u(6.0))
                .h(u(24.0))
                .px(u(11.0))
                .rounded(u(6.0))
                .border_1()
                .cursor(pointer())
                .font_weight(FontWeight::MEDIUM)
                .text_size(u(12.5))
                .map(|d| if on { d.border_color(ca("accent", 0.45)).bg(ca("accent", 0.2)).text_color(c("hi")) } else { d.border_color(transparent_black()).text_color(c("txt3")).hover(|s| s.text_color(c("hi"))) })
                .aria_label(t(key))
                .aria_selected(on)
                .child(t(key))
                .child(div().font_family(mono()).text_size(u(11.0)).text_color(c("dim")).child(n.to_string()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.online = value;
                    cx.notify();
                }))
        };
        let search = field(&self.search, active || searching, 32.0)
            .child(ui::icon(icons::FIND, 15.0 / ui::TEXT, c(if active || searching { "accent-soft" } else { "txt3" })).absolute().left(u(11.0)))
            .pl(u(35.0))
            .max_w(u(340.0))
            .ml_auto()
            .when(!searching, |d| {
                d.child(
                    div()
                        .flex_none()
                        .px(u(5.0))
                        .rounded(u(4.0))
                        .border_1()
                        .border_color(ca("accent", 0.24))
                        .bg(white().opacity(0.03))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(u(10.5))
                        .line_height(u(16.0))
                        .text_color(c("txt3"))
                        .child(if cfg!(windows) { "Ctrl+F" } else { "⌘F" }),
                )
            })
            .when(searching, |d| {
                d.child(
                    div()
                        .id("clear")
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(u(20.0))
                        .rounded_full()
                        .bg(ca("accent", 0.18))
                        .cursor(pointer())
                        .hover(|s| s.bg(ca("accent", 0.35)))
                        .aria_label(t("cloud.friends.searchClear"))
                        .tooltip(ui::tip(t("cloud.friends.searchClear")))
                        .child(ui::icon(icons::CLOSE, 0.65, c("txt2")))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.clear_search(window, cx);
                            this.find(window, cx);
                        })),
                )
            });
        div()
            .flex()
            .items_center()
            .gap(u(14.0))
            .mb(u(12.0))
            .child(section(&t("cloud.friends.title"), count, c("txt3"), c("dim")))
            .child(div().flex().flex_none().p(u(3.0)).rounded(u(8.0)).border_1().border_color(ca("accent", 0.2)).bg(black().opacity(0.25)).child(seg("all", "cloud.friends.segAll", total, false, cx)).child(seg("online", "cloud.friends.segOnline", online, true, cx)))
            .child(search)
    }

    pub(super) fn columns(&self) -> u16 {
        match self.width {
            w if w <= 560.0 => 1,
            w if w <= 860.0 => 2,
            w if w <= 1180.0 => 3,
            w if w <= 1500.0 => 4,
            _ => 5,
        }
    }

    pub(super) fn grid(&self) -> Div {
        div().grid().grid_cols(self.columns()).gap(u(10.0))
    }
}

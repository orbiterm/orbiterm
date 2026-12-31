//! The grid of friends: a tile, the header with the search, the columns.
use super::*;

/// A card's height, and what is between two.
pub(super) const TILE: f32 = 84.0;
const GAP: f32 = 10.0;

/// Which of a list's cards (or rows of them) are on the screen, and two more each way. `start`: where the first begins in what
/// scrolls; `step`: from one to the next.
pub(super) fn seen(scroll: Pixels, start: Pixels, view: Pixels, step: Pixels, count: usize) -> std::ops::Range<usize> {
    // A list that got shorter is scrolled back only when it is laid out.
    let from = (-scroll - start).min(step * count as f32 - view);
    ((from / step).floor() - 2.0).max(0.0) as usize..(((from + view) / step).ceil() + 2.0).max(0.0) as usize
}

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
    field_of(input, on, height, true)
}

/// The "add a friend" field: `.fr-field input`, 13 px at 500; its placeholder is regular in txt3.
pub(super) fn add_field(input: &Entity<InputState>, on: bool, height: f32) -> Div {
    field_of(input, on, height, false)
}

/// `.fr-field input`: the page's colours and a placeholder in txt3.
pub(super) fn add_style() -> InputEditorStyle {
    InputEditorStyle { foreground: c("hi"), muted_foreground: c("txt3"), background: black().opacity(0.004), border: black().opacity(0.004), caret: hand::caret(c("accent")), placeholder_weight: Some(FontWeight::NORMAL), ..InputEditorStyle::default() }
}

fn field_of(input: &Entity<InputState>, on: bool, height: f32, searches: bool) -> Div {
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
        .border_color(if on { hand::rim(0.8) } else { either(ca("accent", 0.24), ui::line()) })
        .bg(black().opacity(if on { 0.42 } else { 0.34 }))
        .as_field()
        .when(on && !hand::own(), |d| d.shadow(vec![shade(ca("accent", 0.14), 0.0, 0.0, 3.0)]))
        .font_family(sans())
        .text_size(u(13.0))
        .font_weight(either(FontWeight::MEDIUM, FontWeight::NORMAL))
        .text_color(c("hi"))
        .children(hand::prompt(searches))
        .child(div().flex_1().min_w_0().child(Input::new(input)))
}

/// "FRIENDS 12"
pub(super) fn section(title: &str, count: String, col: Hsla, count_col: Hsla, waits: bool) -> Div {
    if let Some(own) = hand::section_in(&upper(title), waits.then(|| c("violet"))) {
        let count = if hand::characters() { format!("({count})") } else { count };
        return own.h(u(26.0)).text_size(u(11.0)).child(div().text_color(c("sky")).font_weight(FontWeight::NORMAL).child(count));
    }
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(u(8.0))
        .h(u(26.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(u(11.0))
        .text_color(col)
        .child(spaced(&upper(title), 0.07))
        .child(div().font_family(orbiterm_ui::sysmono()).text_color(count_col).child(upper(&count)))
}

/// "#1234" behind a name: it gives way four times as fast.
pub(super) fn name_tag(text: impl IntoElement) -> Div {
    let mut d = div();
    d.style().flex_shrink = Some(4.0);
    d.min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().when(!hand::own(), |d| d.italic().font_weight(FontWeight::MEDIUM)).text_size(u(12.5)).text_color(c("txt3")).child(text)
}

/// Their header and cards at their own size while they load, so nothing jumps when they come.
pub(super) fn skeleton(grid: Div, cx: &App) -> Stateful<Div> {
    let bone = |h: f32| orbiterm_ui::motion::bone(cx).flex_none().h(u(h)).rounded(u(8.0));
    let widths = [(0.64, 0.40, 0.56), (0.52, 0.48, 0.62), (0.72, 0.36, 0.50), (0.58, 0.44, 0.66), (0.46, 0.52, 0.54)];
    let head = div().flex().items_center().gap(u(14.0)).h(u(32.0)).mt(u(22.0)).mb(u(12.0)).child(bone(12.0).w(u(88.0))).child(bone(30.0).w(u(168.0))).child(bone(32.0).flex_1().max_w(u(340.0)).ml_auto());
    let grid = grid.children((0..10).map(|i| {
        let (a, b, d) = widths[i % 5];
        div()
            .flex()
            .gap(u(12.0))
            .h(u(TILE))
            .p(u(12.0))
            .rounded(u(10.0))
            .border_1()
            .border_color(orbiterm_ui::hand::rim(0.12))
            .bg(orbiterm_ui::hand::well(0.16))
            .child(bone(44.0).w(u(44.0)).rounded(u(7.0)))
            .child(div().flex().flex_col().flex_1().gap(u(7.0)).pt(u(2.0)).child(bone(13.0).w(relative(a))).child(bone(11.0).w(relative(b))).child(bone(16.0).w(relative(d))))
    }));
    div().id("loading").role(Role::Status).aria_label(t("common.loading")).child(head).child(grid)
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
            let col = if hand::own() { "amber" } else if f.nudge.unread > 0 { "accent-soft" } else { "txt2" };
            return bright(base, f.nudge.unread > 0).text_color(c(col)).child(ui::icon(NUDGE, either(12.0, 16.0) / ui::TEXT, c(col))).child(line(if mine { "cloud.friends.nudgeMine" } else { "cloud.friends.nudgeTheirs" }, at));
        }
        if let Some((mine, at)) = f.atk_last.filter(|_| rocket > msg) {
            return bright(base, f.atk_unseen > 0).text_color(either(c("accent-soft"), c("amber"))).child(ui::glyphs::sign("rocket", "🚀", 16.0)).child(line(if mine { "cloud.friends.rocketMine" } else { "cloud.friends.rocketTheirs" }, at));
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

    /// The rows of friends that are on the screen.
    pub(super) fn rows_seen(&self, cards: usize, window: &Window) -> std::ops::Range<usize> {
        let view = self.scroll.bounds().size.height;
        let view = if view > px(0.0) { view } else { window.viewport_size().height };
        seen(self.scroll.offset().y, self.top, view, u(TILE + GAP).to_pixels(window.rem_size()), cards.div_ceil(self.columns() as usize))
    }

    /// Finds where the cards begin, for `rows_seen`.
    pub(super) fn find_top(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (this, scroll, known) = (cx.weak_entity(), self.scroll.clone(), self.top);
        let find = move |b: Bounds<Pixels>, _: &mut Window, cx: &mut App| {
            let top = (b.top() - scroll.bounds().top() - scroll.offset().y).round();
            if top != known {
                cx.defer(move |cx| {
                    let _ = this.update(cx, |p, cx| {
                        p.top = top;
                        cx.notify();
                    });
                });
            }
        };
        canvas(find, |_, _, _, _| {}).w_full().h(px(0.0))
    }

    /// A card that isn't on the screen: only its place, which the keys go by.
    pub(super) fn unseen(&self, card: Card, d: Div, window: &Window) -> Stateful<Div> {
        let (Card::In(id) | Card::Out(id) | Card::Friend(id)) = &card;
        let d = d.relative().id(SharedString::from(format!("off-{id}")));
        self.placed(card, d, window)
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
        let badge = f.badge.as_ref().and_then(|(id, tier)| hooks.badge.as_ref().map(|b| b(id, *tier, 18.0 / ui::TEXT, cx)));
        let id = |s: &str| SharedString::from(format!("{s}-{}", f.id));
        let strike = hooks.strike.as_ref().and_then(|s| s(&f.id, (13.0, 13.0, 44.0), cx));
        let (m, p) = (f.id.clone(), f.id.clone());
        // Its edge, its light outside and inside (`.mn-row.fire`).
        let lit = |usual: Hsla| if f.fire > 0 { c(if f.fire >= 2 { "sky" } else { "warn" }) } else { usual };
        let fire = (f.fire > 0).then(|| if f.fire >= 2 { [0x82beff, 0x2878ff, 0x3c8cff] } else { [0xff8008, 0xff5a00, 0xff6400] }.map(|v| Hsla::from(rgb(v))));
        let tile = div()
            .id(id("fr"))
            .group("tile")
            .relative()
            .flex()
            .gap(u(12.0))
            .min_w_0()
            .h(u(TILE))
            .p(u(12.0))
            .rounded(u(10.0))
            .border_1()
            .cursor(pointer())
            .map(|d| if hand::own() {
                let (edge, ground) = match (on, hand::blocks()) {
                    (true, true) => (ca("accent", 0.5), ca("accent", 0.07)),
                    (false, true) => (transparent_black(), hand::wash(0.16)),
                    _ => (ui::hair(), transparent_black()),
                };
                d.border_color(lit(edge)).bg(ground)
            } else if on { d.border_color(ca("green", 0.45)).bg(linear_gradient(160.0, linear_color_stop(ca("green", 0.08), 0.0), linear_color_stop(black().opacity(0.16), 0.6))) } else { d.border_color(orbiterm_ui::hand::rim(0.12)).bg(orbiterm_ui::hand::well(0.16)) })
            .when(on && hand::characters(), |d| d.child(div().absolute().left_0().top_0().bottom_0().w(u(2.0)).bg(c("green"))))
            .when_some(fire.filter(|_| !hand::own()), |d, [edge, out, within]| {
                d.shadow(vec![shade(out.opacity(0.55), 0.0, 14.0, 0.0), shade(edge.opacity(if f.fire >= 2 { 0.9 } else { 0.85 }), 0.0, 0.0, 1.0), BoxShadow { inset: true, ..shade(within.opacity(0.2), 0.0, 16.0, 0.0) }])
            })
            .hover(|s| if hand::own() { s.border_color(hand::on()).bg(hand::touch(0.08)) } else { s.border_color(ca("accent", 0.55)).bg(ca("accent", 0.08)) })
            .aria_label(format!("{}, {}", f.label(), person::presence_label(f.seen(), f.afk)))
            .tooltip(ui::tip(match f.fire {
                0 => hover,
                1 => format!("{} · {hover}", t("leaderboard.fire.onFire")),
                _ => format!("{} · {hover}", t("leaderboard.fire.hottest")),
            }))
            .when(joined && !crate::native::reduce_motion(), |d| {
                let tint = div().absolute().inset(px(-1.0)).rounded(u(10.0)).border_1().border_color(c("accent")).bg(ca("accent", 0.3));
                d.child(tint.with_animation(id("joined"), Animation::new(Duration::from_millis(1200)).with_easing(orbiterm_ui::ease::ease_out), |d, p| d.opacity(1.0 - p)))
            })
            .children(hooks.tongues.as_ref().filter(|_| f.fire > 0).map(|t| div().absolute().inset_0().rounded(u(10.0)).overflow_hidden().child(t(f.fire, i as u32))))
            .child(
                portrait(f.avatar.as_deref(), f.nick.as_deref().unwrap_or(&f.name), f.level, 44.0, if on { Ring::On } else { Ring::Off }, cx)
                    .child(div().absolute().right(u(either(-6.5, -5.0))).bottom(u(either(-6.5, -5.0))).child(person::ringed_dot(f.seen(), 11.0, either(2.5, 2.0), 8.0, either(rgb(0x130c07).into(), c("bg"))))),
            )
            .child(self.tile_text(f, name, tag, badge))
            .child(self.tile_buttons(f, cx))
            .when_some(strike, |d, s| d.left(u(s.shake.0)).top(u(s.shake.1)).child(div().absolute().inset(px(-1.0)).overflow_hidden().child(s.over)))
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| if ev.click_count() >= 2 { this.chat(&p, cx) } else { this.profile(&p, cx) }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| this.open_menu(&m, ev.position, window, cx)));
        self.placed(Card::Friend(f.id.clone()), tile, window)
    }

    /// The tile's middle: the name and what goes with it, what they are doing, their level and last day.
    fn tile_text(&self, f: &Friend, name: StyledText, tag: StyledText, badge: Option<AnyElement>) -> Div {
        let count = f.unread_all();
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
                    .child(div().min_w_0().overflow_hidden().text_ellipsis().font_weight(either(FontWeight::SEMIBOLD, FontWeight::BOLD)).text_size(u(13.5)).text_color(either(c("hi"), c(if f.on() { "sky" } else { "txt" }))).when(hand::own(), |d| d.group_hover("tile", |s| s.text_color(hand::on()))).child(name))
                    .child(name_tag(tag))
                    .when(f.admin, |d| d.child(admin_mark(Mark::Row)))
                    .children(badge.map(|b| div().flex_none().ml(u(6.0)).mr(u(4.0)).child(b)))
                    .when(f.fire >= 2 && hand::own(), |d| d.child(div().id("five").flex().flex_none().items_center().text_color(c("sky")).font_weight(FontWeight::BOLD).text_size(u(12.0)).tooltip(ui::tip(t("leaderboard.fire.fiveDays"))).child("5").child(ui::glyphs::sign("flame", "🔥", 12.0))))
                    .when(f.fire >= 2 && !hand::own(), |d| d.child(div().id("five").flex_none().px(u(5.0)).rounded(u(3.0)).border_1().border_color(rgba(0x96c8fff2)).bg(rgba(0x040a24d1)).text_color(white()).font_family(sans()).font_weight(FontWeight::EXTRA_BOLD).text_size(u(10.0)).line_height(u(14.0)).tooltip(ui::tip(t("leaderboard.fire.fiveDays"))).child(spaced("5🔥", 0.02))))
                    .when(count > 0, |d| d.child(div().ml_auto().pl(u(4.0)).flex_none().child(person::unread(count, 12.8)))),
            )
            .child(self.sub(f))
            .child(
                div().flex().items_center().gap(u(8.0)).mt_auto().min_w_0().children(level_and_rank(f.level, 11.5)).child(
                    div()
                        .flex()
                        .flex_none()
                        .items_baseline()
                        .gap(u(10.0))
                        .ml_auto()
                        .font_family(orbiterm_ui::sysmono())
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(u(11.0))
                        .line_height(relative(1.0))
                        .text_color(c("txt3"))
                        .children(f.last24.filter(|s| *s > 0).map(|s| {
                            div()
                                .id("last24")
                                .flex()
                                .items_baseline()
                                .gap(u(3.0))
                                .tooltip(ui::tip(t("cloud.friends.last24")))
                                .child(div().font_weight(FontWeight::SEMIBOLD).text_size(u(11.5)).text_color(c("hi")).child(xp::dur(s)))
                                .child(div().font_family(sans()).font_weight(FontWeight::SEMIBOLD).text_size(u(9.5)).text_color(c("dim")).child(spaced(&upper(&t("cloud.friends.h24")), 0.06)))
                        }))
                        .children(f.last.as_ref().map(|l| data::day_month(l.at))),
                ),
            )
    }

    /// The buttons that show when the pointer is over the tile, on a ground that covers what is under them.
    fn tile_buttons(&self, f: &Friend, cx: &mut Context<Self>) -> Stateful<Div> {
        let hooks = hooks(cx);
        let small = |name: &'static str, svg: &'static str, label: &str| {
            div()
                .id(name)
                .group(name)
                .flex()
                .items_center()
                .justify_center()
                .size(u(26.0))
                .rounded(u(4.0))
                .when(!hand::own(), |d| d.border_1().border_color(ca("accent", 0.35)).bg(black().opacity(0.4)))
                .cursor(pointer())
                .hover(|s| s.border_color(c("accent")).shadow(vec![ui::notice::light(ca("accent", 0.35), 10.0)]))
                .aria_label(t(label))
                .tooltip(ui::tip(t(label)))
                .child(ui::icon(svg, either(15.0, 16.0) / ui::TEXT, either(c("txt"), c("txt2"))).group_hover(name, |s| s.text_color(either(c("hi"), hand::on()))))
        };
        let (a, b) = (f.id.clone(), f.id.clone());
        let ground: Hsla = either(rgb(0x261508).into(), c("bg"));
        div()
            .id("buttons")
            .absolute()
            .right(u(9.0))
            .bottom(u(8.0))
            .flex()
            .items_start()
            .gap(u(5.0))
            .pl(u(14.0))
            .when(!hand::own(), |d| d.child(div().absolute().left_0().top_0().bottom_0().w(u(12.0)).bg(linear_gradient(90.0, linear_color_stop(ground.opacity(0.0), 0.0), linear_color_stop(ground, 1.0)))))
            .child(div().absolute().left(u(12.0)).right_0().top_0().bottom_0().bg(ground))
            .when(!hooks.locking.is_some_and(|on| on(&f.id, cx)), |d| d.opacity(0.0).group_hover("tile", |s| s.opacity(1.0)))
            .transition(ui::motion::ms(120).calm())
            // A click between them is not one on the card.
            .on_click(|_, _, cx| cx.stop_propagation())
            .children(hooks.attack.as_ref().map(|h| h(&f.id, cx)))
            .child(small("profile", parts::PERSON, "cloud.friends.profile").on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.profile(&a, cx);
            })))
            .child(small("chat", BUBBLE, "cloud.friends.messageTip").on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.chat(&b, cx);
            })))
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
                .cursor(pointer())
                .font_weight(FontWeight::MEDIUM)
                .text_size(u(12.5))
                .line_height(relative(1.0))
                .group(id)
                .map(|d| if hand::own() {
                    if on { d.font_weight(FontWeight::BOLD).as_chosen() } else { d.text_color(c("txt2")).hover(|s| s.text_color(hand::on())) }
                } else if on { d.shadow(vec![BoxShadow { inset: true, ..shade(ca("accent", 0.45), 0.0, 0.0, 1.0) }]).bg(orbiterm_ui::hand::pick(0.2)).text_color(c("hi")) } else { d.text_color(c("txt3")).hover(|s| s.text_color(c("hi"))) })
                .aria_label(t(key))
                .aria_selected(on)
                .child(t(key))
                .child(div().font_family(orbiterm_ui::sysmono()).text_size(u(11.0)).map(|d| if hand::own() { d.font_weight(FontWeight::NORMAL) } else { d.text_color(c("dim")) }).child(n.to_string()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.online = value;
                    cx.notify();
                }))
        };
        let search = field(&self.search, active || searching, 32.0)
            .map(|d| match hand::own() {
                true => d,
                false => d.child(ui::icon(LOOK_FOR, 15.0 / ui::TEXT, c(if active || searching { "accent-soft" } else { "txt3" })).absolute().left(u(11.0))).pl(u(35.0)),
            })
            .max_w(u(340.0))
            .ml_auto()
            .when(!searching, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .min_w(u(18.0))
                        .h(u(18.0))
                        .px(u(5.0))
                        .rounded(u(4.0))
                        .map(|d| match hand::own() {
                            true => d.bg(c("txt2")).text_color(c("bg")),
                            false => d.border_1().border_b_2().border_color(ca("accent", 0.24)).bg(white().opacity(0.03)).text_color(c("txt3")),
                        })
                        .font_weight(either(FontWeight::SEMIBOLD, FontWeight::BOLD))
                        .text_size(u(10.5))
                        .line_height(relative(1.0))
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
                        .cursor(pointer())
                        .map(|d| match hand::own() {
                            true => d.text_color(c("red")).hover(|s| s.text_color(hand::on())),
                            false => d.bg(ca("accent", 0.18)).text_color(c("txt2")).hover(|s| s.bg(ca("accent", 0.35)).text_color(c("hi"))),
                        })
                        .aria_label(t("cloud.friends.searchClear"))
                        .tooltip(ui::tip(t("cloud.friends.searchClear")))
                        .child(drawing(CLEAR, 11.0))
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
            .child(section(&t("cloud.friends.title"), count, c("txt3"), c("dim"), false))
            .child(div().flex().flex_none().when(!hand::own(), |d| d.p(u(3.0)).rounded(u(8.0)).border_1().border_color(ca("accent", 0.2)).bg(black().opacity(0.25))).child(seg("all", "cloud.friends.segAll", total, false, cx)).child(seg("online", "cloud.friends.segOnline", online, true, cx)))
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
        div().grid().grid_cols(self.columns()).gap(u(GAP))
    }
}

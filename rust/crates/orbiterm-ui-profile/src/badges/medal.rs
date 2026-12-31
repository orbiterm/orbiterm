//! The medal word: its gold, the running edge and the menu.
use super::*;
use crate::badge_art::Shade;
use crate::badge_reveal::shine;
use orbiterm_ui::ease::{ease_in_out, frames, track};
use orbiterm_ui::shape;
use orbiterm_ui_moments::words::{self, Look, Pose, Shelf, Words};

const GOLD: u32 = 0xffc440;
/// How wide the medal stands, in css pixels.
const MEDAL: f32 = 132.0;

/// At level 60: this year's Service Medal waits, in gold with light running round its edge, and a button that asks once more
/// before the level goes back to 1.
pub(super) struct Medal {
    pub(super) store: Entity<Store>,
    pub(super) asking: bool,
    pub(super) busy: bool,
    pub(super) _sub: Subscription,
    shelf: Shelf,
    /// The title's letters, and the same filled with its gradient.
    gilded: Option<(Rc<Words>, Rc<Words>)>,
}

/// The gold button, a light crossing it now and then; a greyer one that answers nothing while the server is `busy`.
pub(super) fn gold(id: &'static str, label: String, now: f32, busy: bool) -> Stateful<Div> {
    let k = (now / 2.6).fract();
    let toned = move |color: u32, by: f32| {
        let Rgba { r, g, b, a } = rgb(color);
        // `filter: grayscale(0.6)`, or the brightness under the mouse.
        let (grey, much) = (0.2126 * r + 0.7152 * g + 0.0722 * b, if busy { 0.6 } else { 0.0 });
        let one = |v: f32| ((v + (grey - v) * much) * by).min(1.0);
        Rgba { r: one(r), g: one(g), b: one(b), a }
    };
    // `linear-gradient(180deg, #ffe08a, #ffb627 55%, #e08a0c)`.
    let face = move |by: f32| {
        let down = |a: u32, b: u32| linear_gradient(180.0, linear_color_stop(toned(a, by), 0.0), linear_color_stop(toned(b, by), 1.0));
        div()
            .absolute()
            .inset_0()
            .child(div().absolute().top_0().left_0().right_0().h(relative(0.55)).rounded_t(p(6.0)).bg(down(0xffe08a, 0xffb627)))
            .child(div().absolute().bottom_0().left_0().right_0().h(relative(0.45)).rounded_b(p(6.0)).bg(down(0xffb627, 0xe08a0c)))
    };
    // It calls: its shadow turns into a glow and back (`sm-call`).
    let call = if busy { 0.0 } else { track(&[(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)], ease_in_out, (now / 1.8).fract()) };
    let color = orbiterm_ui::mix(black().opacity(0.45), Hsla::from(rgb(GOLD)).opacity(0.75), call);
    let shadow = BoxShadow { offset: point(px(0.0), px(4.0 * (1.0 - call))), ..light(color, 14.0 + 8.0 * call) };
    div()
        .id(id)
        .group(id)
        .relative()
        .overflow_hidden()
        .flex_none()
        .px(p(22.0))
        .py(p(13.0))
        .rounded(p(6.0))
        .shadow(vec![shadow])
        .child(face(1.0))
        .when(!busy, |d| d.cursor_pointer().child(face(1.1).opacity(0.0).group_hover(id, |s| s.opacity(1.0))))
        .child(div().absolute().inset_0().rounded(p(6.0)).border_1().border_color(Hsla::from(rgb(0xfff0c8)).opacity(0.6)))
        .text_color(rgb(0x2a1a00))
        .font_weight(FontWeight::BLACK)
        .whitespace_nowrap()
        .aria_label(label.clone())
        .child(div().relative().child(shape::spaced(&label, 0.14)))
        .when(k > 0.55, |d| d.child(gleam(ease_in_out((k - 0.55) / 0.45), 5.2, 0.75, track(&[(0.55, 0.0), (0.6, 1.0), (1.0, 0.0)], ease_in_out, k), 6.0)))
}

/// The banner's edge, 2 px wide: gold with a white light running round it (`.sm-banner::before`, a cone that turns once in
/// 3.5 s and is seen only at the edge).
fn running_edge(now: f32) -> impl IntoElement {
    let dim = Rgba { a: 0.35, ..rgb(GOLD) };
    let places = [(0.62, dim), (0.74, rgb(0xffe08a)), (0.76, rgb(0xffffff)), (0.88, dim)].map(|(at, c)| (at, [c.r * c.a, c.g * c.a, c.b * c.a, c.a]));
    let draw = move |b: Bounds<Pixels>, window: &mut Window| {
        let (round, wide) = (p(8.0).to_pixels(window.rem_size()), px(2.0));
        let color = |at: Point<Pixels>| {
            let d = at - b.center();
            let turn = d.x.as_f32().atan2(-d.y.as_f32()) / std::f32::consts::TAU;
            let [r, g, b, a] = frames(&places, |t| t, (turn - now / 3.5).rem_euclid(1.0));
            Hsla::from(Rgba { r: r / a, g: g / a, b: b / a, a })
        };
        // The straight sides in pieces, each one between the colours of its ends.
        let mut side = |from: Point<Pixels>, along: Point<f32>, long: Pixels| {
            let n = (long / px(12.0)).ceil().max(1.0);
            let step = long / n;
            for i in 0..n as usize {
                let at = |i: f32| from + point(step * (along.x * i), step * (along.y * i));
                let (a, z) = (at(i as f32), at(i as f32 + 1.0));
                let piece = Bounds::new(a, if along.x > 0.0 { size(step, wide) } else { size(wide, step) });
                let angle = if along.x > 0.0 { 90.0 } else { 180.0 };
                window.paint_quad(fill(piece, linear_gradient(angle, linear_color_stop(color(a), 0.0), linear_color_stop(color(z), 1.0))));
            }
        };
        let (w, h) = (b.size.width - round * 2.0, b.size.height - round * 2.0);
        side(b.origin + point(round, px(0.0)), point(1.0, 0.0), w);
        side(b.bottom_left() + point(round, -wide), point(1.0, 0.0), w);
        side(b.origin + point(px(0.0), round), point(0.0, 1.0), h);
        side(b.top_right() + point(-wide, round), point(0.0, 1.0), h);
        for (right, low) in [(false, false), (true, false), (true, true), (false, true)] {
            let place = Bounds::new(point(if right { b.right() - round } else { b.left() }, if low { b.bottom() - round } else { b.top() }), size(round, round));
            // The banner's whole edge, seen only in this corner.
            let edge = quad(b, round, transparent_black(), wide, color(place.center()), BorderStyle::Solid);
            window.with_content_mask(Some(ContentMask { bounds: place }), |window| window.paint_quad(edge));
        }
    };
    canvas(|_, _, _| (), move |b, _, window, _| draw(b, window)).absolute().inset_0().size_full()
}

/// `linear-gradient(100deg, #2e2510, #15161b 50%, #18171c)` with the medal's light on it.
fn ground(q: Hsla) -> Div {
    let two = |a: Hsla, from: f32, b: Hsla, to: f32| linear_gradient(100.0, linear_color_stop(a, from), linear_color_stop(b, to));
    let warm = Hsla::from(rgb(0x2e2510));
    let layer = || div().absolute().inset(px(2.0)).rounded(p(6.0)).overflow_hidden();
    div()
        .absolute()
        .inset_0()
        .child(layer().bg(two(rgb(0x15161b).into(), 0.5, rgb(0x18171c).into(), 1.0)))
        .child(layer().bg(two(warm, 0.0, warm.opacity(0.0), 0.5)).child(gradient::spot(q.opacity(0.4), (0.09, 0.5), Far::Corner, 0.32)))
}

/// The medal with its light: rays turning behind it, a gleam that crosses it every 3.2 s; it floats up and down.
fn medal(id: &str, tier: i64, q: Hsla, now: f32, cx: &mut App) -> Div {
    let shades = [Shade { down: 0.0, soft: 16.0, color: q.opacity(0.85) }, Shade { down: 6.0, soft: 10.0, color: black().opacity(0.6) }];
    let picture = art::art(id, tier, (MEDAL / 12.5 * 14.0) as u32, true, cx);
    let gleams = picture.0.filter(|_| !picture.1).map_or_else(Vec::new, |p| shine(&p, ease_in_out(((now / 3.2).fract() - 0.55).max(0.0) / 0.45)));
    let rays = canvas(|_, _, _| {}, move |b, _, window, _| {
        // `inset: -30%`, and the mask's 20 % and 68 % of the way to that box's corner.
        let far = b.size.width.as_f32() * 1.6 / std::f32::consts::SQRT_2;
        orbiterm_ui_moments::reveal::rays(window, b.center(), (0.2 * far, 0.68 * far), 6.0, 20.0, now * 20.0, Hsla::from(rgb(0xffdc8c)).opacity(0.22));
    });
    let lift = -3.0 + 3.0 * (now * std::f32::consts::TAU / 3.8).cos();
    div()
        .relative()
        .flex_none()
        .size(p(MEDAL))
        .child(rays.absolute().inset_0().size_full())
        .child(div().absolute().left_0().top(p(lift)).child(art::shaded(id, tier, MEDAL / 12.5, true, &shades, cx)).children(gleams))
}

/// The medals you have, lit, and the next one's place, beating.
fn pips(id: &str, have: i64, now: f32) -> impl Iterator<Item = Div> + use<'_> {
    (0..6).map(move |i| {
        let color = art::glow(id, i + 1);
        if hand::own() {
            let square = div().size(p(8.0)).mx(p(2.0)).border_1().border_color(color);
            return if i < have { square.bg(color) } else { square.when(i == have, |d| d.border_dashed()) };
        }
        let beat = track(&[(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)], ease_in_out, (now / 1.2).fract());
        let (fill, glow) = if i < have { (1.0, 8.0) } else if i == have { (0.12 + 0.58 * beat, 10.0 * beat) } else { (0.12, 0.0) };
        let side = 11.0;
        let diamond = canvas(
            |_, _, _| (),
            move |b, _, window, _| {
                let (mid, r) = (b.center(), b.size.width / 2.0);
                let corners = |r: Pixels| [point(mid.x, mid.y - r), point(mid.x + r, mid.y), point(mid.x, mid.y + r), point(mid.x - r, mid.y)];
                let mut diamond = |mut path: PathBuilder, r: Pixels, color: Hsla| {
                    path.add_polygon(&corners(r), true);
                    if let Ok(path) = path.build() {
                        window.paint_path(path, color);
                    }
                };
                diamond(PathBuilder::fill(), r, color.opacity(fill));
                diamond(PathBuilder::stroke(px(1.5)), r - px(0.75), color.opacity(0.9));
            },
        )
        .absolute()
        .inset_0()
        .size_full();
        let round = div().absolute().inset(p(4.0)).rounded(p(3.0)).when(glow > 0.0, |d| d.shadow(vec![light(color.opacity(0.9), glow)]));
        div().relative().size(p(side * 1.41)).child(round).child(diamond)
    })
}

impl Medal {
    /// Take it, or the question whether you mean it.
    fn action(&self, now: f32, cx: &mut Context<Self>) -> Div {
        if hand::own() {
            return self.action_in_keys(cx);
        }
        if self.asking {
            div()
                .flex()
                .flex_wrap()
                .justify_end()
                .items_center()
                .gap(p(10.0))
                .child(div().text_color(rgb(0xffd76a)).font_weight(FontWeight::BOLD).child(t("badges.medal.ask")))
                .child(gold("sm-yes", t("badges.medal.yes"), now, self.busy).when(!self.busy, |d| d.on_click(cx.listener(|m, _, _, cx| m.take(cx)))))
                .child(
                    div()
                        .id("sm-no")
                        .px(p(14.0))
                        .py(p(12.0))
                        .rounded(p(6.0))
                        .border_1()
                        .border_color(white().opacity(0.25))
                        .text_color(rgb(0xc9ced4))
                        .cursor_pointer()
                        .hover(|s| s.border_color(white().opacity(0.5)))
                        .aria_label(t("badges.medal.cancel"))
                        .child(t("badges.medal.cancel"))
                        .on_click(cx.listener(|m, _, _, cx| m.ask(false, cx))),
                )
        } else {
            div().child(gold("sm-get", t("badges.medal.get"), now, false).on_click(cx.listener(|m, _, _, cx| m.ask(true, cx))))
        }
    }
}

impl Medal {
    /// The same in the two themes' keys.
    fn action_in_keys(&self, cx: &mut Context<Self>) -> Div {
        let key = |id: &'static str, label: String| div().id(id).flex_none().px(p(18.0)).py(p(10.0)).font_weight(FontWeight::BOLD).whitespace_nowrap().cursor(shape::pointer()).role(Role::Button).tab_index(0).aria_label(label.clone()).child(label);
        if !self.asking {
            return div().child(key("sm-get", t("badges.medal.get")).as_main_key().hover(|s| s.as_main_key_over()).on_click(cx.listener(|m, _, _, cx| m.ask(true, cx))));
        }
        let yes = key("sm-yes", t("badges.medal.yes"));
        let yes = if self.busy { hand::resting(yes) } else { yes.as_main_key().hover(|s| s.as_main_key_over()).on_click(cx.listener(|m, _, _, cx| m.take(cx))) };
        let no = key("sm-no", t("badges.medal.cancel")).text_color(c("txt2")).as_key().hover(|s| s.as_key_over()).on_click(cx.listener(|m, _, _, cx| m.ask(false, cx)));
        div().flex().flex_wrap().justify_end().items_center().gap(p(10.0)).child(div().text_color(c("txt3")).child(t("badges.medal.ask"))).child(yes).child(no)
    }
}

impl Render for Medal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some((year, have)) = self.waits(cx) else { return div().into_any_element() };
        let (id, next) = (format!("service-{year}"), have + 1);
        let q = art::glow(&id, next);
        // It moves with less motion too, as in main.
        let now = common::clock();
        if hand::own() {
            // This year's medal is yours to take: a frame in amber round it, and nothing that moves.
            let name = tp("badges.medal.title", &[("year", &year.to_string())]);
            let said = if have > 0 { tp("badges.medal.textNext", &[("level", &next.to_string())]) } else { t("badges.medal.textFirst") };
            let words = div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(p(6.0))
                .child(crate::stats::label(t("badges.medal.level60")))
                .child(div().text_color(c("amber")).font_weight(FontWeight::BOLD).text_size(p(19.5)).line_height(p(26.0)).child(shape::spaced(&name, 0.02)))
                .child(div().text_color(c("txt2")).child(said))
                .child(div().flex().items_center().mt(p(2.0)).h(p(16.0)).children(pips(&id, have, now)).child(div().ml(p(8.0)).text_color(c("txt3")).text_size(p(11.0)).child(tp("badges.medal.pips", &[("have", &have.to_string())]))));
            let frame = div().relative().flex().items_center().gap(p(24.0)).px(p(24.0)).py(p(18.0)).mb(p(18.0)).border_1().as_sheet(c("amber")).bg(transparent_black());
            return frame.font_family(common::sans()).text_size(p(13.0)).line_height(p(18.0)).child(art::shaded(&id, next, MEDAL / 12.5, true, &[], cx)).child(words).child(div().flex_shrink(1.0).child(self.action(now, cx))).into_any_element();
        }
        let title = self.title(year, window);
        div()
            .relative()
            .flex()
            .items_center()
            .gap(p(24.0))
            .px(p(24.0))
            .py(p(18.0))
            .mb(p(18.0))
            .rounded(p(8.0))
            .overflow_hidden()
            .shadow(vec![light(Hsla::from(rgb(GOLD)).opacity(0.25), 28.0)])
            .font_family(common::sans())
            .text_size(p(13.0))
            .line_height(p(18.0))
            .child(ground(q))
            .child(running_edge(now))
            .child(common::turning(33))
            .child(medal(&id, next, q, now, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(p(6.0))
                    .child(div().text_color(rgb(0xffd76a)).text_size(p(10.14)).font_weight(FontWeight::EXTRA_BOLD).child(shape::spaced(&t("badges.medal.level60"), 0.3)))
                    .child(title)
                    .child(div().text_color(rgb(0xd4d7dc)).child(if have > 0 { tp("badges.medal.textNext", &[("level", &next.to_string())]) } else { t("badges.medal.textFirst") }))
                    .child(div().flex().items_center().mt(p(2.0)).h(p(16.0)).ml(p(-2.25)).gap(p(2.5)).children(pips(&id, have, now)).child(div().ml(p(10.25)).text_color(rgb(MUTED)).text_size(p(11.05)).child(tp("badges.medal.pips", &[("have", &have.to_string())])))),
            )
            .child(div().relative().flex_shrink(1.0).child(self.action(now, cx)))
            .into_any_element()
    }
}

impl Medal {
    /// Its name, filled with gold from light to dark.
    fn title(&mut self, year: i32, window: &Window) -> Div {
        let text = tp("badges.medal.title", &[("year", &year.to_string())]);
        let size = p(26.0).to_pixels(window.rem_size()).as_f32();
        let light = words::Shade::filter(size * 12.0 / 26.0, Hsla::from(rgb(GOLD)).opacity(0.45));
        let look = || Look { family: common::sans(), size, weight: FontWeight::BLACK, apart: 0.06, tall: 1.05, shades: vec![light], blur: 0.0, fine: 1.0 };
        let words = self.shelf.words(("title", 0), &[(text, rgb(0xffc840).into())], look, size, window);
        let gilded = self.gilded.take().filter(|(of, _)| Rc::ptr_eq(of, &words)).unwrap_or_else(|| {
            let gold = words.filled(&[(0.0, rgb(0xfff6d6).into()), (0.55, rgb(0xffc840).into()), (1.0, rgb(0xd98c10).into())]);
            (words, Rc::new(gold))
        });
        let view = gilded.1.view(Pose::default());
        self.gilded = Some(gilded);
        view
    }

    pub(super) fn new(store: Entity<Store>, cx: &mut Context<Self>) -> Self {
        let sub = cx.observe(&store, |_, _, cx| cx.notify());
        Medal { store, asking: false, busy: false, _sub: sub, shelf: Shelf::default(), gilded: None }
    }

    /// The badge of this year and the levels of it held; none while no medal waits.
    pub(super) fn waits(&self, cx: &App) -> Option<(i32, i64)> {
        use chrono::Datelike;
        let mine = self.store.read(cx).mine()?;
        mine.get("prestige").filter(|p| jb(p, "can"))?;
        let year = chrono::Local::now().year();
        let have = list(mine, "badges").iter().find(|b| js(b, "id") == format!("service-{year}")).map_or(0, |b| int(b, "tier"));
        (have < 6).then_some((year, have))
    }

    pub(super) fn take(&mut self, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();
        let task = online::ask(cx, orbiterm_cloud::badges::prestige);
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| {
                m.busy = false;
                match r {
                    Ok(v) => {
                        m.asking = false;
                        let year = js(&v, "badge");
                        orbiterm_ui::layer::toast(tp("badges.toast.medalDone", &[("year", year.get(8..).unwrap_or("")), ("level", &int(&v, "tier").to_string())]), cx);
                        if let Some(o) = online::Online::global(cx) {
                            o.read(cx).cloud.kick();
                        }
                        m.store.update(cx, |s, cx| s.load_mine(cx));
                    }
                    Err(e) => orbiterm_ui::layer::toast_error(t(if e.message() == "not_yet" { "badges.toast.notYet" } else { "badges.toast.failedDo" }), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn ask(&mut self, on: bool, cx: &mut Context<Self>) {
        self.asking = on;
        cx.notify();
    }
}

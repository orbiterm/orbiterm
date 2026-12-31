//! The photos and videos under the words: a tile for each, with its small picture, its name, and how far it has gone up.

use super::*;
use orbiterm_ui::notice::light;

/// A ring that fills as `percent` goes up (a file's upload), or the number in brackets.
fn ring(percent: u32) -> AnyElement {
    if hand::own() {
        let over = div().absolute().inset_0().flex().items_center().justify_center().bg(c("bg").opacity(0.8));
        return over.text_color(c("accent")).font_weight(FontWeight::BOLD).text_size(rem(0.6875)).child(format!("[{percent}%]")).into_any_element();
    }
    let d = rem(2.375);
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(rem(0.375))
        .bg(c("deep").opacity(0.58))
        .text_color(c("hi"))
        .font_weight(FontWeight::BOLD)
        .text_size(rem(0.6875))
        .line_height(relative(1.0))
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let centre = bounds.center();
                    let r = bounds.size.width.min(bounds.size.height) * 0.4;
                    let stroke = bounds.size.width.min(bounds.size.height) * 0.075;
                    let mut full = PathBuilder::stroke(stroke);
                    full.move_to(point(centre.x, centre.y - r));
                    full.arc_to(point(r, r), px(0.0), false, true, point(centre.x, centre.y + r));
                    full.arc_to(point(r, r), px(0.0), false, true, point(centre.x, centre.y - r));
                    if let Ok(path) = full.build() {
                        window.paint_path(path, parts::cream(0.16));
                    }
                    let p = percent.min(99) as f32 / 100.0;
                    if p > 0.0 {
                        let a = p * std::f32::consts::TAU;
                        let end = point(centre.x + r * a.sin(), centre.y - r * a.cos());
                        let mut arc = PathBuilder::stroke(stroke);
                        arc.move_to(point(centre.x, centre.y - r));
                        arc.arc_to(point(r, r), px(0.0), p > 0.5, true, end);
                        if let Ok(path) = arc.build() {
                            window.paint_path(path, c("accent-soft"));
                        }
                        for tip in [point(centre.x, centre.y - r), end] {
                            window.paint_quad(fill(Bounds::centered_at(tip, size(stroke, stroke)), c("accent-soft")).corner_radii(stroke / 2.0));
                        }
                    }
                },
            )
            .absolute()
            .size(d),
        )
        .child(div().child(format!("{percent}%")))
        .into_any_element()
}

/// A sign on a corner of a picture, in the two themes: on the page's own ground.
fn corner(d: Div) -> Div {
    d.absolute().top_0().right_0().w(rem(1.5)).h(rem(1.25)).flex().items_center().justify_center().bg(c("bg"))
}

/// How large a sign on a picture is there: eight squares, or as the thin ones are.
fn mark_size() -> f32 {
    if hand::characters() { 8.0 } else { 11.0 }
}

impl FeedbackWindow {
    pub(super) fn tile(&self, i: usize, f: &Taken, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (id, meta, ring_on) = (f.id, f.meta(), self.same == Some(f.id));
        let tile = div()
            .flex_none()
            .w(rem(6.5))
            .child(self.picture(i, f, &meta, cx))
            .child(self.remove_button(f, cx))
            .child(
                div()
                    .id(("fbk-cap", id as usize))
                    .tooltip(ui::tip(f.name.clone()))
                    .mt(rem(0.3125))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(rem(0.65625))
                    .line_height(relative(1.25))
                    .text_color(if ring_on { c("amber") } else { c("txt2") })
                    .child(parts::mid(&f.name, 16))
                    .child(div().text_color(c("dim")).child(meta)),
            );
        parts::fade_in(("fbk-in", id as usize), 180, tile)
    }

    /// The small picture, which opens the large one.
    fn picture(&self, i: usize, f: &Taken, meta: &str, cx: &Context<Self>) -> Stateful<Div> {
        let (id, ring_on, this) = (f.id, self.same == Some(f.id), cx.weak_entity());
        div()
            .id(("fbk-pic", id as usize))
            .relative()
            .block()
            .w(rem(6.5))
            .h(rem(4.875))
            .rounded(rem(0.375))
            .bg(c("deep"))
            .cursor(ui::shape::pointer())
            .aria_label(tp("cloud.feedback.openAria", &[("name", &f.name), ("meta", meta)]))
            .when(ring_on && !hand::own(), |d| d.shadow(vec![light(ca("amber", 0.45), 14.0), BoxShadow { spread_radius: cpx(2.0), ..light(c("amber"), 0.0) }]))
            .when(hand::own(), |d| {
                let frame = div().absolute().inset(px(-1.0)).border_1().border_color(if ring_on { c("amber") } else { ui::hair() }).when(ring_on, |d| d.border_dashed());
                d.group("fbk-pic").bg(c("bg")).child(frame.group_hover("fbk-pic", |s| s.border_color(hand::on())))
            })
            .child(match &f.thumb {
                Some(t) => img(t.clone()).size_full().rounded(rem(0.375)).into_any_element(),
                None => div()
                    .size_full()
                    .rounded(rem(0.375))
                    .border_1()
                    .border_color(parts::cream(0.1))
                    .when(hand::own(), |d| d.border_0())
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(c(hand::either("txt3", "sky")))
                    .font_weight(FontWeight::BOLD)
                    .text_size(rem(0.625))
                    .child(ui::shape::spaced_line(&files::doc_label(f), 0.08))
                    .into_any_element(),
            })
            .when(f.kind == Kind::Video, |d| {
                d.child(
                    div().absolute().inset_0().flex().items_center().justify_center().child(
                        div()
                            .size(rem(1.75))
                            .rounded_full()
                            .bg(c("bg").opacity(0.62))
                            .border_1()
                            .border_color(parts::cream(0.22))
                            .shadow(vec![BoxShadow { offset: point(px(0.0), cpx(2.0)), ..light(black().opacity(0.5), 10.0) }])
                            .when(hand::own(), |d| d.bg(c("bg")).border_0())
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(if hand::own() { parts::glyph(parts::PLAY, mark_size(), c("accent")) } else { parts::glyph(parts::PLAY, 12.0, white()).ml(cpx(2.0)) }),
                    ),
                )
                .children(f.length().map(|l| div().absolute().right(rem(0.3125)).bottom(rem(0.3125)).px(rem(0.3125)).py(rem(0.125)).rounded(rem(0.25)).bg(black().opacity(0.7)).text_color(white()).font_weight(FontWeight::SEMIBOLD).text_size(rem(0.65625)).line_height(relative(1.0)).child(l)))
            })
            .children(self.mark(i, f))
            .on_click(move |_, window, cx| {
                if this.read_with(cx, |t, _| t.sending).unwrap_or(true) {
                    return;
                }
                super::super::quick::open(this.clone(), id, window, cx);
            })
    }

    /// Over the picture while files go up: it waits, goes up, is up, or didn't get there.
    fn mark(&self, i: usize, f: &Taken) -> Option<AnyElement> {
        let chip = |tone: &str, icon: &'static str, tint: Hsla| {
            if hand::own() {
                return corner(div()).child(parts::glyph(icon, mark_size(), c(tone)));
            }
            let at = div().absolute().right(rem(0.3125)).top(rem(0.3125)).size(rem(1.125)).rounded_full();
            at.bg(c(tone)).shadow(vec![light(ca(tone, 0.6), 8.0)]).flex().items_center().justify_center().child(parts::glyph(icon, 10.0, tint))
        };
        let wait = || {
            let over = div().absolute().inset_0().flex().items_center().justify_center().rounded(rem(0.375)).bg(c("deep").opacity(0.62));
            over.text_color(c("txt3")).font_weight(FontWeight::SEMIBOLD).text_size(rem(0.625)).child(ui::shape::spaced_line(&t("cloud.feedback.wait"), 0.04))
        };
        Some(match *self.up.as_ref()?.get(i)? {
            None => wait().into_any_element(),
            Some(Going::Sent(sent)) => ring((sent * 100 / f.size.max(1)).min(99) as u32).into_any_element(),
            Some(Going::Ended(true)) => chip("green", parts::CHECK, c("ink")).into_any_element(),
            Some(Going::Ended(false)) => chip("red", parts::WARN, white()).into_any_element(),
        })
    }

    fn remove_button(&self, f: &Taken, cx: &Context<Self>) -> Stateful<Div> {
        let id = f.id;
        div()
            .id(("fbk-x", id as usize))
            .absolute()
            .top(rem(-0.4375))
            .right(rem(-0.4375))
            .size(rem(1.25))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(c("bg").opacity(0.78))
            .border_1()
            .border_color(parts::cream(0.2))
            .shadow(vec![BoxShadow { offset: point(px(0.0), cpx(1.0)), ..light(black().opacity(0.5), 4.0) }])
            .cursor(ui::shape::pointer())
            .group("fbk-x")
            .occlude()
            .when(hand::own(), |d| d.top_0().right_0().w(rem(1.5)).h(rem(1.25)).bg(c("bg")).border_0())
            .hover(|s| s.bg(if hand::own() { c("bg") } else { c("red") }))
            .aria_label(tp("cloud.feedback.removeAria", &[("name", &f.name)]))
            .tooltip(ui::tip(t("cloud.feedback.remove")))
            .child(if hand::own() { parts::glyph(parts::X, mark_size(), c("red")).group_hover("fbk-x", |s| s.text_color(hand::on())) } else { parts::glyph(parts::X, 11.0, c("txt")).group_hover("fbk-x", |s| s.text_color(white())) })
            .when(self.sending, |d| d.invisible())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.remove(id, cx);
            }))
    }
}

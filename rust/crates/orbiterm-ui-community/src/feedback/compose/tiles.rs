//! The photos and videos under the words: a tile for each, with its small picture, its name, and how far it has gone up.

use super::*;

/// A ring that fills as `percent` goes up (a file's upload).
fn ring(percent: u32) -> impl IntoElement {
    let d = rem(2.375);
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(c("deep").opacity(0.58))
        .text_color(c("hi"))
        .font_weight(FontWeight::BOLD)
        .text_size(rem(0.6875))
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
                        window.paint_path(path, hsla(0.09, 1.0, 0.95, 0.16));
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
                    }
                },
            )
            .absolute()
            .size(d),
        )
        .child(div().child(format!("{percent}%")))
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
                    .text_color(if ring_on { c("amber") } else { c("txt2") })
                    .child(parts::mid(&f.name, 16))
                    .child(div().text_color(if ring_on { c("amber") } else { c("dim") }).child(meta)),
            );
        arrive(("fbk-in", id as usize), 0, tile)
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
            .overflow_hidden()
            .rounded(rem(0.375))
            .bg(c("deep"))
            .cursor_pointer()
            .aria_label(tp("cloud.feedback.openAria", &[("name", &f.name), ("meta", meta)]))
            .when(ring_on, |d| d.border_2().border_color(c("amber")))
            .when(!ring_on, |d| d.border_1().border_color(c("txt").opacity(0.1)))
            .child(match &f.thumb {
                // Its top shows, as a page's `object-position: 50% 0`.
                Some(t) => {
                    let size = t.size(0);
                    let high = 6.5 * size.height.0 as f32 / size.width.0.max(1) as f32;
                    img(t.clone()).w_full().h(rem(high.max(4.875))).object_fit(ObjectFit::Cover).into_any_element()
                }
                None => div().size_full().flex().items_center().justify_center().text_color(c("txt3")).font_weight(FontWeight::BOLD).text_size(rem(0.625)).child(files::doc_label(f)).into_any_element(),
            })
            .when(f.kind == Kind::Video, |d| {
                d.child(
                    div().absolute().inset_0().flex().items_center().justify_center().child(
                        div().size(rem(1.75)).rounded_full().bg(c("bg").opacity(0.62)).border_1().border_color(white().opacity(0.22)).flex().items_center().justify_center().child(ui::icon(parts::PLAY, 0.8, white())),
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
        let up = self.up.as_ref()?;
        let sent = up.sent[i];
        let chip = |bg: Hsla, icon: &'static str, tint: Hsla| div().absolute().right(rem(0.3125)).top(rem(0.3125)).size(rem(1.125)).rounded_full().bg(bg).flex().items_center().justify_center().child(ui::icon(icon, 0.7, tint));
        Some(if i > up.now || (sent == 0 && up.now == i) {
            div().absolute().inset_0().flex().items_center().justify_center().bg(c("deep").opacity(0.62)).text_color(c("txt3")).font_weight(FontWeight::SEMIBOLD).text_size(rem(0.625)).child(t("cloud.feedback.wait")).into_any_element()
        } else if i == up.now {
            ring((sent * 100 / f.size.max(1)).min(99) as u32).into_any_element()
        } else if sent >= f.size {
            chip(c("green"), parts::CHECK, c("ink")).into_any_element()
        } else {
            chip(c("red"), parts::WARN, white()).into_any_element()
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
            .border_color(white().opacity(0.2))
            .text_color(c("txt"))
            .cursor_pointer()
            .hover(|s| s.bg(c("red")).text_color(white()))
            .aria_label(tp("cloud.feedback.removeAria", &[("name", &f.name)]))
            .tooltip(ui::tip(t("cloud.feedback.remove")))
            .child(ui::icon(parts::X, 0.7, c("txt")))
            .when(self.sending, |d| d.invisible())
            .on_click(cx.listener(move |this, _, _, cx| {
                // The picture under its corner must not open as well.
                cx.stop_propagation();
                this.remove(id, cx);
            }))
    }
}

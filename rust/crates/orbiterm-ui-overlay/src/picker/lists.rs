//! The picker's two lists: the usual places on the left, the shown folder's folders on the right.

use super::*;

/// The small text of the lists' headings and badges.
const SMALL: f32 = 9.84;

impl Picker {
    pub(super) fn side(&self, turn: f32, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let head = |text: String, first: bool| {
            // A long one goes on in a second line, word by word.
            let last = text.split(' ').count() - 1;
            let words = text.split(' ').enumerate().map(|(i, w)| spaced(&if i < last { format!("{w} ") } else { w.into() }, if hand::characters() { 0.06 } else { 0.18 }));
            let d = div().flex().flex_wrap().flex_none().mx(px(8.0)).mt(px(if first { 2.0 } else { 10.0 })).mb(px(4.0)).text_color(hand::heading(c("accent")));
            d.text_size(px(SMALL)).line_height(px(13.0)).font_weight(FontWeight::BOLD).children(words)
        };
        let mut col = div()
            .id("pk-side")
            .flex()
            .flex_col()
            .w(px(200.0))
            .flex_none()
            .overflow_y_scroll()
            .scroll_bar(orbiterm_ui::scroll::thin())
            .px(px(6.0))
            .py(px(10.0))
            .map(|d| if hand::own() { d.relative().child(hand::upright().absolute().top_0().right_0()) } else { d.border_r_1().border_color(hand::rim(0.2)).bg(hand::well(0.12)) })
            .child(head(t("picker.favorites"), true));
        match &self.places {
            Some(pl) => {
                for (i, f) in pl.favorites.iter().enumerate() {
                    col = col.child(self.place(("fav", i), f, glyph(f.icon), None, cx));
                }
                if !pl.recents.is_empty() {
                    col = col.child(head(t("picker.recent"), false));
                    for (i, r) in pl.recents.iter().enumerate() {
                        col = col.child(self.place(("rec", i), r, "✻", Some(format!("{} · {}", parent(&tild(&r.path)), since(r.at))), cx));
                    }
                }
            }
            None => col = col.child(skeletons(2, turn)),
        }
        col
    }

    fn place(&self, id: (&'static str, usize), p: &Place, glyph: &str, sub: Option<String>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let path = p.path.clone();
        let on = p.path == self.cwd;
        // A name or a path that is too long runs out of the row and is cut there, without dots.
        let words = div().flex_none().whitespace_nowrap().child(p.name.clone()).when_some(sub, |d, s| d.child(div().text_size(px(10.2)).line_height(px(14.0)).text_color(c("dim")).child(s)));
        div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .px(px(8.0))
            .py(px(4.0))
            .rounded(px(4.0))
            .cursor(shape::pointer())
            .overflow_hidden()
            .text_color(match (on, hand::own()) {
                (true, false) => c("hi"),
                (true, true) => hand::on(),
                (false, own) => c(if own { "txt2" } else { "txt" }),
            })
            .map(|d| if on { d.bg(hand::pick(0.2)).when(hand::own(), |d| d.shadow(vec![edge(2.0)])) } else { d.hover(|d| d.bg(hand::touch(0.1))) })
            .tooltip(orbiterm_ui::tip(tild(&p.path)))
            .aria_label(p.name.clone())
            .text_selectable(true)
            .on_click(cx.listener(move |this, _, window, cx| this.go(path.clone(), None, window, cx)))
            .child(div().flex_none().w(px(14.0)).text_center().text_color(c(hand::either("accent", "orange"))).child(glyph.to_owned()))
            .child(words)
    }

    pub(super) fn list_el(&mut self, turn: f32, cx: &mut Context<Self>) -> AnyElement {
        let boxed = || div().px(px(8.0)).py(px(6.0));
        if self.loading {
            return boxed().child(skeletons(3, turn)).into_any_element();
        }
        let told = |color: Hsla, text: String| boxed().child(div().px(px(10.0)).py(px(30.0)).text_center().text_color(color).child(text)).into_any_element();
        if let Some(e) = self.list.as_ref().and_then(|l| l.error.clone()) {
            return told(c("red"), format!("⚠ {e}: {}", tild(&self.cwd)));
        }
        if self.visible.is_empty() {
            let text = if self.query.is_empty() { t("picker.empty.none") } else { tp("picker.empty.filter", &[("q", &self.query)]) };
            return match hand::waits(&text, false) {
                Some(text) => boxed().child(div().px(px(10.0)).py(px(30.0)).text_center().text_color(c("dim")).child(text)).into_any_element(),
                None => told(c("dim"), text),
            };
        }
        uniform_list("pk-rows", self.visible.len(), cx.processor(|this, range: std::ops::Range<usize>, _, cx| range.map(|v| this.row(v, cx)).collect::<Vec<_>>()))
            .track_scroll(&self.scroll)
            .scroll_bar(orbiterm_ui::scroll::thin())
            .size_full()
            .px(px(8.0))
            .py(px(6.0))
            .into_any_element()
    }

    fn row(&self, v: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(e) = self.entry(v) else { return div().into_any_element() };
        let on = self.sel == Some(v);
        let badge = |text: String, color: Hsla, line: f32| {
            if hand::own() {
                return div().text_color(color).font_weight(FontWeight::BOLD).whitespace_nowrap().child(text);
            }
            div().px(px(5.0)).border_1().border_color(color.opacity(line)).text_color(color).text_size(px(SMALL)).line_height(px(13.0)).whitespace_nowrap().child(text)
        };
        let path = e.path.clone();
        let come = if cx.reduce_motion() { 1.0 } else { out(part(self.listed, v.min(18) as f32 * 14.0, 250.0)) };
        let own = hand::own().then(|| div().flex().flex_none().items_center().w(px(26.0)).h(px(22.0)).child(icon(crate::icons::FOLDER_LINE, 0.0, if on { hand::on() } else { c("sky") }).size(px(16.0))));
        let folder = own.unwrap_or_else(|| div()
            .relative()
            .w(px(26.0))
            .h(px(22.0))
            .flex_none()
            .child(icon(crate::icons::FOLDER_FILL, 0.0, ca("accent", 0.2)).size(px(22.0)))
            .child(div().absolute().inset_0().child(icon(crate::icons::FOLDER_LINE, 0.0, if on { c("accent-pale") } else { c("accent") }).size(px(22.0)))));
        let badges = div()
            .flex()
            .flex_none()
            .gap(px(hand::either(5.0, 10.0)))
            .when(e.worktree, |d| d.child(badge(t("picker.badge.worktree"), c("amber"), 0.5)))
            .when(e.git && !e.worktree, |d| d.child(badge(t("picker.badge.git"), c("green"), 0.45)))
            .when(e.claude, |d| d.child(badge(t("picker.badge.claude"), c(hand::either("accent-soft", "violet")), 0.5)));
        div()
            .id(("pk-row", v))
            .role(Role::ListItem)
            .aria_label(e.name.clone())
            .text_selectable(true)
            .relative()
            .w_full()
            .top(px(5.0 * (1.0 - come)))
            .h(px(30.0))
            .px(px(8.0))
            .rounded(px(4.0))
            .opacity(come * if e.hidden { 0.55 } else { 1.0 })
            .map(|d| {
                if on {
                    d.bg(hand::pick(0.22)).shadow(vec![edge(hand::either(3.0, 2.0))])
                } else {
                    d.hover(|d| d.bg(hand::touch(0.08)))
                }
            })
            .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                if ev.click_count() >= 2 {
                    this.go(path.clone(), None, window, cx);
                } else {
                    this.select(v, window, cx);
                }
            }))
            // A date on two lines makes the grid's track 32 high: it grows down, and the rest sits in its middle.
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .min_h(px(30.0))
                    .child(folder)
                    .child(one_line(e.name.clone()).flex_1().text_color(if on { hand::either(c("hi"), hand::on()) } else { c("hi") }))
                    .child(badges)
                    .child(div().w(px(70.0)).flex_none().text_right().text_color(c("dim")).child(if e.modified > 0.0 { since(e.modified) } else { String::new() })),
            )
            .into_any_element()
    }
}

/// The light at the left end of what is picked.
fn edge(wide: f32) -> BoxShadow {
    BoxShadow { color: hand::on(), offset: point(px(wide), px(0.0)), blur_radius: px(0.0), spread_radius: px(0.0), inset: true }
}

/// `n` bars where rows are still to come, a light going over them (`cw-shim`: a ground twice as wide as the bar, moving right).
fn skeletons(n: usize, turn: f32) -> AnyElement {
    if hand::own() {
        return div().flex().flex_col().gap(px(2.0)).py(px(2.0)).children((0..n).map(|_| div().flex().items_center().h(px(30.0)).child(hand::dashes()))).into_any_element();
    }
    let (faint, lit) = (ca("accent", 0.05), ca("accent", 0.14));
    let half = move |from: Hsla, to: Hsla| div().h_full().w(relative(0.25)).bg(linear_gradient(90.0, linear_color_stop(from, 0.0), linear_color_stop(to, 1.0)));
    div().flex().flex_col().gap(px(2.0)).py(px(2.0)).children((0..n).map(move |_| {
        let light = div().absolute().top_0().left(relative(-3.0 + 2.0 * turn)).w(relative(4.0)).h_full().flex();
        div().relative().h(px(30.0)).rounded(px(4.0)).overflow_hidden().child(light.child(half(faint, lit)).child(half(lit, faint)).child(half(faint, lit)).child(half(lit, faint)))
    })).into_any_element()
}

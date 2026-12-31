//! What stands around the saved chats: the find field, the bar over the list while chats are picked, the bar that folds the list away,
//! and the list with nothing in it.

use super::saved::bare;
use super::*;

/// The key on the fold bar, in text `size` em big.
fn key_cap(key: String, size: f32) -> Div {
    if hand::own() {
        return div().flex_none().text_color(c("txt3")).text_size(em(size)).font_weight(FontWeight::NORMAL).child(key);
    }
    let size = size * 0.88;
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(em(1.55 * size))
        .px(em(0.4 * size))
        .border_1()
        .border_b_2()
        .border_color(ca("accent-soft", 0.45))
        .rounded(em(0.3 * size))
        .bg(hand::well(0.25))
        .text_color(c("txt2"))
        .text_size(em(size))
        .line_height(relative(1.0))
        .font_weight(FontWeight::SEMIBOLD)
        .child(key)
}

/// The list's room under its last line, in em.
pub(super) const FOOT: f32 = 1.2;

/// The two arrows of the fold bar.
const UP: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 6.4 5 3.4 8 6.4"/></svg>"##;
const DOWN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" fill="none" stroke="#000" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 3.6 5 6.6 8 3.6"/></svg>"##;

impl ChatsView {
    /// What a press on the bar or on the panel's tag does now, with its key.
    pub(super) fn fold_hint(&self, cx: &App) -> String {
        let key = &self.hub.read(cx).list.chats_key;
        let what = t(if self.saved_shown { "chats.fold.title.hide" } else { "chats.fold.title.show" });
        if key.is_empty() { what } else { format!("{what} ({key})") }
    }

    /// Where the saved chats begin: a label with "Hide ⌘B", or one wide button while they are folded.
    pub(super) fn fold_bar(&self, cx: &Context<Self>) -> AnyElement {
        let key = self.hub.read(cx).list.chats_key.clone();
        let label = if self.saved_shown { t("chats.fold.hideAria") } else { tp("chats.fold.show", &[("count", &self.list.saved.to_string())]) };
        let bar = div()
            .id("fold-bar")
            .group("fold-bar")
            .relative()
            .flex_none()
            .cursor_pointer()
            .aria_label(label)
            .tooltip(ui::tip(self.fold_hint(cx)))
            .on_hover(self.watch_over("fold-bar".into(), cx))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_saved(cx)));
        if self.saved_shown {
            return bar.child(self.fold_open(key)).into_any_element();
        }
        // The way back is always on screen, over the cards that go on under it.
        let bar = bar.pb(em(0.1)).block_mouse_except_scroll().child(self.dropping_in(self.fold_shut(key), self.fs));
        ui::pinned::at_foot(div().pt(em(0.8)).child(bar), em(FOOT)).into_any_element()
    }

    fn fold_open(&self, key: String) -> Div {
        // `.pill`: text at .84 of the list's, and its own measures in em of that.
        const PILL: f32 = 0.84;
        if hand::own() {
            let pill = div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .gap(em(0.4))
                .h(em(1.7))
                .px(em(0.6))
                .text_color(c("txt2"))
                .as_key()
                .group_hover("fold-bar", |s| s.text_color(hand::on()))
                .children(own::drawn("chev-u", 8.0, c("txt2")).map(|s| s.group_hover("fold-bar", |s| s.text_color(hand::on()))))
                .child(t("chats.fold.hide"))
                .when(!key.is_empty(), |d| d.child(key_cap(key, 1.0)))
                .children(self.ring(&Stop::Fold, px(0.0), 3.0));
            return own::part(&t("chats.fold.saved"), Some(self.list.saved.to_string()), Some(pill.into_any_element()));
        }
        let light = BoxShadow::new(px(0.0), px(0.0), ca("accent", 0.35)).blur_radius(cpx(10.0));
        div()
            .flex()
            .items_center()
            .gap(em(0.6))
            .pt(em(0.9))
            .pb(em(0.35))
            .pl(em(0.5))
            .pr(em(0.1))
            .child(div().flex_none().text_color(c("txt3")).text_size(em(0.78)).font_weight(FontWeight::BOLD).child(shape::spaced(&shape::upper(&t("chats.fold.saved")), 0.14)))
            .child(div().flex_none().text_color(c("dim")).text_size(em(0.78)).child(shape::spaced(&self.list.saved.to_string(), 0.04)))
            .child(div().flex_1().h(cpx(1.0)).bg(ui::hair()).transition(ui::motion::ms_out(150).calm()).group_hover("fold-bar", |s| s.bg(hand::touch(0.35))))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(em(0.4 * PILL))
                    .h(em(2.1 * PILL))
                    .pl(em(0.55 * PILL))
                    .pr(em(0.45 * PILL))
                    .border_1()
                    .border_color(hand::rim(0.5))
                    .rounded(em(0.4 * PILL))
                    .bg(hand::wash(0.1))
                    .text_color(c("accent-soft"))
                    .text_size(em(PILL))
                    .font_weight(FontWeight::BOLD)
                    .transition(ui::motion::ms_out(150).calm())
                    .group_hover("fold-bar", move |s| s.border_color(c("accent")).bg(hand::touch(0.22)).text_color(c("hi")).shadow(vec![light]))
                    .child(icon(UP, 0.9 * PILL, c("accent-soft")).transition(ui::motion::ms_out(150).calm()).group_hover("fold-bar", |s| s.text_color(c("hi"))))
                    .child(shape::spaced(&t("chats.fold.hide"), 0.05))
                    .when(!key.is_empty(), |d| d.child(key_cap(key, PILL)))
                    .relative()
                    .children(self.ring(&Stop::Fold, self.fs * 0.4 * PILL, 3.0)),
            )
    }

    fn fold_shut(&self, key: String) -> Div {
        if hand::own() {
            let words = div()
                .flex()
                .flex_col()
                .gap(em(0.15))
                .flex_1()
                .min_w_0()
                .child(one_line(tp("chats.fold.show", &[("count", &self.list.saved.to_string())])).font_weight(FontWeight::BOLD))
                .child(one_line(t("chats.fold.sub")).text_color(c("txt3")).text_size(em(0.9)));
            let key = div()
                .relative()
                .flex()
                .items_center()
                .gap(em(0.75))
                .min_h(em(3.0))
                .pt(em(0.5))
                .pb(em(0.5))
                .pl(em(0.6))
                .pr(em(0.7))
                .text_color(c("accent"))
                .as_key()
                .group_hover("fold-bar", |s| s.text_color(hand::on()).bg(hand::touch(0.0)))
                .children(own::drawn("chev-d", 8.0, c("accent")).map(|s| div().flex().flex_none().justify_center().w(em(1.4)).child(s.group_hover("fold-bar", |s| s.text_color(hand::on())))))
                .child(words)
                .when(!key.is_empty(), |d| d.child(key_cap(key, 1.0)))
                .children(self.ring(&Stop::Fold, px(0.0), 3.0));
            return div().bg(hand::over_page(c("panel"))).child(key);
        }
        let over = self.over(&SharedString::from("fold-bar"));
        let fs = self.fs;
        let light = move |top: f32, around: f32| {
            vec![BoxShadow::new(px(0.0), cpx(1.0), ca("accent-soft", top)).inset(), BoxShadow::new(px(0.0), px(0.0), ca("accent", around)).blur_radius(fs * 1.4)]
        };
        let warm = |from: f32, to: f32| linear_gradient(90.0, linear_color_stop(ca("accent", from), 0.0), linear_color_stop(ca("accent", to), 1.0));
        // Its own solid ground, so that no card shows through.
        div().rounded(em(0.5)).bg(c("panel").opacity(1.0)).child(
            div()
                .flex()
                .items_center()
                .gap(em(0.75))
                .min_h(em(3.6))
                .pt(em(0.5))
                .pb(em(0.5))
                .pl(em(0.6))
                .pr(em(0.7))
                .border_1()
                .border_color(hand::rim(0.55))
                .rounded(em(0.5))
                .bg(warm(0.22, 0.06))
                .shadow(light(0.14, 0.1))
                .transition(ui::motion::ms_out(150).calm())
                .group_hover("fold-bar", move |s| s.border_color(c("accent")).bg(warm(0.32, 0.1)).shadow(light(0.2, 0.3)))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(em(2.2))
                        .rounded_full()
                        .border_1()
                        .border_color(hand::rim(0.75))
                        .bg(hand::wash(0.18))
                        .transition(ui::motion::ms_out(150).calm())
                        .group_hover("fold-bar", |s| s.bg(c("accent")))
                        .child(ui::motion::toward("fold-down", if over { 0.12 } else { 0.0 }, Duration::from_millis(200), move |down| {
                            icon(DOWN, 1.0, c(if over { "ink" } else { "accent-pale" })).relative().top(em(down)).transition(ui::motion::ms_out(150).calm()).into_any_element()
                        }).curve(ui::ease::rest).calm()),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(em(0.15))
                        .flex_1()
                        .min_w_0()
                        .child(
                            one_line(tp("chats.fold.show", &[("count", &self.list.saved.to_string())]))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c("accent-pale"))
                                .group_hover("fold-bar", |s| s.text_color(c("hi"))),
                        )
                        .child(one_line(t("chats.fold.sub")).text_color(c("txt3")).text_size(em(0.9))),
                )
                .when(!key.is_empty(), |d| d.child(key_cap(key, 1.0)))
                .relative()
                .children(self.ring(&Stop::Fold, self.fs * 0.5, 3.0)),
        )
    }

    pub(super) fn bulk_bar(&self, cx: &Context<Self>) -> impl IntoElement {
        let button = |id: &'static str, text: String| div().id(id).flex().items_center().h(em(1.9)).px(em(0.7)).rounded(em(0.3)).border_1().cursor_pointer().child(text);
        let main = |d: Stateful<Div>| if hand::own() { d.text_color(c("accent")).as_key().hover(|s| s.as_key_over()) } else { d.border_color(transparent_black()).bg(c("accent")).text_color(c("ink")) };
        div()
            .flex()
            .items_center()
            .gap(em(0.6))
            .mt(em(0.5))
            .pt(em(0.3))
            .pr(em(0.2))
            .pl(em(0.4))
            .text_color(hand::heading(c("accent-soft")))
            .font_weight(FontWeight::SEMIBOLD)
            .child(self.list.picked_text.clone())
            .child(div().flex_1())
            .child(main(button("bulk-archive", t("chats.bulk.archive"))).on_click(cx.listener(|this, _, _, cx| {
                let model = &this.hub.read(cx).chats;
                let folders = !model.selected_folders.is_empty();
                let keys: Vec<String> = if folders { model.selected_folders.iter().cloned().collect() } else { model.selected_chats.iter().cloned().collect() };
                this.leave(keys, cx, move |this, cx| this.edit(cx, |m| if folders { m.set_selected_folders(true) } else { m.archive_picked() }));
            })))
            .child(button("bulk-delete", t("chats.bulk.delete")).tooltip(ui::tip(t("chats.bulk.delete.title"))).border_color(c("red")).text_color(c("red")).as_key().on_click(cx.listener(|this, _, _, cx| {
                let model = &this.hub.read(cx).chats;
                let ids = if model.selected_folders.is_empty() { model.selected_chats.iter().cloned().collect() } else { model.chats_in_folders(&model.selected_folders) };
                cx.emit(ChatsEvent::Delete(ids));
            })))
            .child(bare("bulk-clear", icons::CLOSE, 1.9, t("chats.bulk.clear"), c("txt3")).on_click(cx.listener(|this, _, _, cx| {
                this.edit(cx, |m| m.clear_picked());
            })))
    }

    /// `writes`: the cursor is in it.
    pub(super) fn search_field(&self, writes: bool, cx: &Context<Self>) -> impl IntoElement {
        let typed = !self.page.query.is_empty();
        div()
            // A click elsewhere leaves it, also one on what takes no focus.
            .when(writes, |d| d.on_mouse_down_out(|_, window, cx| window.blur(cx)))
            // Down goes on into the list; Esc clears the words and leaves.
            .capture_action(cx.listener(|this, _: &MoveDown, window, cx| {
                this.at = None;
                this.walk(1, window, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                this.clear_search(cx);
                this.focus.focus(window, cx);
                cx.stop_propagation();
            }))
            .child(
                ui::field_around(
                    Some(match shape::hand() {
                        Hand::Usual => saved::sign(icons::FIND, 1.1, c("txt3")).into_any_element(),
                        Hand::Characters => div().flex_none().text_color(c("warn")).font_weight(FontWeight::BOLD).child(">").into_any_element(),
                        Hand::Blocks => ui::picture(icons::FIND).flex_none().size(cpx(16.0)).text_color(hand::on()).into_any_element(),
                    }),
                    Input::new(&self.search),
                    Some(if typed {
                        // `.x`: 1.6 em, shown while something is typed.
                        bare("chats-clear", icons::CLOSE, 1.6, t("chats.search.clear"), c("txt3"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.clear_search(cx);
                                this.search.update(cx, |s, cx| s.focus(window, cx));
                            }))
                            .into_any_element()
                    } else {
                        div().flex_none().text_color(c("dim")).text_size(em(0.85)).child(if cfg!(target_os = "macos") { "\u{2318}F" } else { "Ctrl+F" }).into_any_element()
                    }),
                )
                .when(hand::own(), |d| d.gap(em(0.6)).h(em(2.3)).px(em(0.3)))
                .when(writes, |d| d.border_color(hand::rim(if hand::own() { 1.0 } else { 0.45 }))),
            )
    }

    pub(super) fn blank(&self, cx: &Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(em(0.5))
            .pt(em(2.2))
            .px(em(1.0))
            .pb(em(1.0))
            .text_center()
            .child(orb())
            .child(div().text_color(hand::heading(c("hi"))).font_family(shape::sans()).font_weight(FontWeight(750.0)).text_size(em(if hand::own() { 1.15 } else { 1.375 })).line_height(relative(1.2)).child(t("chats.blank.title")))
            .child(div().text_color(c("txt2")).text_size(em(0.95)).child(t("chats.blank.text")))
            .child(
                div()
                    .id("blank-open")
                    .mt(em(0.6))
                    .px(em(1.1))
                    .py(em(0.55))
                    .border_1()
                    .border_color(hand::rim(0.45))
                    .rounded(em(0.35))
                    .bg(hand::wash(0.1))
                    .text_color(c("accent-soft"))
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .map(|d| if hand::own() { d.text_color(c("accent")).as_key().hover(|s| s.as_key_over()) } else { d.hover(|s| s.border_color(c("accent")).text_color(c("hi"))) })
                    .child(t("chats.blank.btn"))
                    .on_click(cx.listener(|this, _, _, cx| this.open_folder(cx))),
            )
    }
}

/// The map's shape with a dot that goes round it once in 9 s.
fn orb() -> impl IntoElement {
    const SHAPE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32" fill="none" stroke="#000" stroke-width="1.2"><path d="M16 1.5 29 9v14l-13 7.5L3 23V9z"/></svg>"##;
    // Drawn 6 em wide, the dot 2.1 em from the middle; its light is a picture of its own, in the accent.
    const DOT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 60 60"><circle cx="51" cy="30" r="2.25"/></svg>"##;
    const LIGHT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 60 60"><defs><radialGradient id="l"><stop offset=".2" stop-opacity=".62"/><stop offset=".55" stop-opacity=".22"/><stop offset="1" stop-opacity="0"/></radialGradient></defs><circle cx="51" cy="30" r="8" fill="url(#l)"/></svg>"##;
    let round = |drawing: &str, color: Hsla| {
        let turn = TimedTransformation::new(Duration::from_secs(9)).from(Transformation::rotate(percentage(0.0))).to(Transformation::rotate(percentage(1.0))).always();
        svg().data(drawing.as_bytes()).absolute().left(em(-1.5)).top(em(-1.35)).size(em(6.0)).text_color(color).with_timed_transformation(turn)
    };
    div()
        .relative()
        .w(em(3.0))
        .h(em(3.3))
        .mb(em(0.6))
        .child(orbiterm_ui::picture(SHAPE).size_full().text_color(c("accent")))
        .when(!hand::own(), |d| d.child(round(LIGHT, c("accent"))))
        .child(round(DOT, c("accent-soft")))
}

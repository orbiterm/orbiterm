//! The saved chats of the chats panel: favourites, folders, rows, the find field and the bulk bar.

use super::cards::changes;
use super::*;

impl ChatsView {
    // ---------- the saved chats ----------

    pub(super) fn section(&self, label: String, count: Option<usize>, svg_text: Option<&'static str>) -> Div {
        div()
            .flex()
            .items_center()
            .gap(em(0.6 * 0.78))
            .pt(em(0.78))
            .pb(em(0.45 * 0.78))
            .px(em(0.5 * 0.78))
            .text_size(em(0.78))
            .line_height(relative(1.35))
            .text_color(c("txt3"))
            .when_some(svg_text, |d, s| d.child(icon(s, 0.9, c("amber"))))
            .child(div().flex_none().font_weight(FontWeight::BOLD).child(ui::shape::spaced(&ui::shape::upper(&label), 0.14, em(0.78))))
            .when_some(count, |d, n| d.child(div().flex_none().text_color(c("dim")).child(n.to_string())))
            .child(div().flex_1().h(cpx(1.0)).bg(ui::hair()))
    }

    pub(super) fn row(&self, r: &RowItem, cx: &Context<Self>) -> AnyElement {
        if let Some(field) = self.rename_field(&r.row.id, cx) {
            return div().px(em(0.5)).h(em(2.4)).flex().items_center().child(field).into_any_element();
        }
        let group = SharedString::from(format!("row-{}", r.row.id));
        let mark = match r.state.as_str() {
            _ if r.selected => icon(icons::TICK, 0.96, c("accent")),
            "busy" => icon(icons::HEX, 0.9, c("accent")),
            "idle" => icon(icons::HEX, 0.9, c("cyan")),
            "waiting" => icon(icons::HEX, 0.9, c("warn")),
            _ => icon(icons::HEX_OUTLINE, 0.9, ca("txt3", 0.7)),
        };
        let (row, clicked, star, archive) = (r.row.clone(), r.row.id.clone(), r.row.clone(), r.row.clone());
        div()
            .id(group.clone())
            .group(group.clone())
            .relative()
            .children(self.ring(&Stop::Row(r.row.id.clone())))
            .flex()
            .items_center()
            .gap(em(0.6))
            .h(em(2.4))
            .pl(em(1.3))
            .pr(em(0.55))
            .rounded(em(0.35))
            .cursor_pointer()
            .aria_label(r.label.clone())
            .tooltip(ui::tip(r.tip.clone()))
            .map(|d| {
                if r.front {
                    d.bg(linear_gradient(90.0, linear_color_stop(ca("accent", 0.30), 0.0), linear_color_stop(ca("accent", 0.09), 1.0)))
                } else if r.selected {
                    d.bg(ca("accent", 0.26))
                } else if r.in_window {
                    d.bg(ca("accent", 0.09))
                } else {
                    d.hover(|s| s.bg(ca("accent", 0.07)))
                }
            })
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                let id = clicked.clone();
                let keys = ev.modifiers();
                if keys.shift {
                    let shown = this.list.shown_ids();
                    this.edit(cx, |m| m.pick_among(&id, &shown));
                } else if keys.secondary(cx) || this.list.picked > 0 {
                    this.edit(cx, |m| m.pick(&id));
                } else {
                    cx.emit(ChatsEvent::Open { id, fork: false });
                }
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| this.row_menu(row.clone(), false, ev.position, window, cx)))
            .child(mark)
            .child(one_line(r.title.clone()).flex_1().text_color(if r.front || r.state != "ended" { c("hi") } else { c("txt") }))
            .when(!r.ai.is_empty(), |d| {
                d.child(div().flex_none().px(em(0.35)).border_1().border_color(ca("accent-soft", 0.4)).text_color(c("accent-soft")).text_size(em(0.78)).child(r.ai.clone()))
            })
            .when_some(r.state_word.clone(), |d, word| {
                let color = c(match r.state.as_str() {
                    "busy" => "accent",
                    "idle" => "cyan",
                    _ => "warn",
                });
                d.child(div().flex_none().px(em(0.4)).border_1().border_color(color).text_color(color).text_size(em(0.8)).child(ui::shape::upper(&word)))
            })
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_none()
                    .justify_end()
                    .min_w(em(3.8))
                    .child(if r.row.fav {
                        div().flex().items_center().group_hover(group.clone(), |s| s.invisible()).child(ui::icon(icons::STAR_FILL, 1.1, c("amber"))).into_any_element()
                    } else {
                        div().text_color(c("txt3")).text_size(em(0.88)).group_hover(group.clone(), |s| s.invisible()).child(r.age.clone()).into_any_element()
                    })
                    .child(
                        div()
                            .absolute()
                            .right_0()
                            .top(em(-0.3))
                            .flex()
                            .invisible()
                            .group_hover(group, |s| s.visible())
                            .child(
                                if r.row.fav { ui::icon_button_on("star", icons::STAR_FILL, t("chats.star.remove")) } else { ui::icon_button("star", icons::STAR, t("chats.star.add.title")) }
                                    .size(em(1.8))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.row_action(&star, "favorite", window, cx);
                                    })),
                            )
                            .child(ui::icon_button("archive", icons::ARCHIVE, t("chats.archive.title")).size(em(1.8)).on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.row_action(&archive, "archive", window, cx);
                            }))),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn term_row(&self, item: &TermItem, cx: &Context<Self>) -> impl IntoElement {
        let (show, term) = (item.term.id.clone(), item.term.clone());
        div()
            .id(SharedString::from(format!("term-row-{}", item.term.id)))
            .relative()
            .children(self.ring(&Stop::Term(item.term.id.clone())))
            .flex()
            .items_center()
            .gap(em(0.6))
            .h(em(2.4))
            .pl(em(1.3))
            .pr(em(0.55))
            .rounded(em(0.35))
            .cursor_pointer()
            .hover(|s| s.bg(ca("accent", 0.07)))
            .when(item.term.shown, |d| d.bg(ca("accent", 0.09)))
            .aria_label(item.label.clone())
            .tooltip(ui::tip(item.term.tip.clone()))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(ChatsEvent::ShowTerminal(show.clone()))))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| this.term_menu(term.clone(), ev.position, window, cx)))
            .child(icon(icons::TERMINAL, 1.0, c("cyan")))
            .child(one_line(item.text.clone()).flex_1().text_color(c("txt2")))
    }

    pub(super) fn folder(&self, f: &FolderSection, cx: &Context<Self>) -> impl IntoElement {
        let group = SharedString::from(format!("fold-{}", f.key));
        let (key, cwd, pinned) = (f.key.clone(), f.cwd.clone(), f.pinned);
        let (fold, archive, new) = (f.cwd.clone(), f.cwd.clone(), f.cwd.clone());
        let strip = div()
            .id(group.clone())
            .group(group.clone())
            .flex()
            .items_center()
            .gap(em(0.5))
            .h(em(2.4))
            .pl(em(0.3))
            .pr(em(0.4))
            .rounded(em(0.35))
            .cursor_pointer()
            .text_color(if f.gone { c("dim") } else { c("accent-soft") })
            .map(|d| if f.selected { d.bg(ca("accent", 0.22)) } else { d.hover(|s| s.bg(ca("accent", 0.07))) })
            .tooltip(ui::tip(f.tip.clone()))
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                let pick = ev.modifiers().secondary(cx) || ev.modifiers().shift;
                this.edit(cx, |m| if pick { m.select_folder(&fold) } else { m.toggle_fold(&fold) });
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                this.folder_menu(key.clone(), cwd.clone(), pinned, ev.position, window, cx)
            }))
            .child(icon(if f.shut { icons::CHEVRON_RIGHT } else { icons::CHEVRON_DOWN }, 0.8, c("txt3")))
            .relative()
            .children(self.ring(&Stop::Folder(f.key.clone())))
            .children(crate::companion::mark(format!("side:{}", f.key)))
            .when(f.worktree.is_some(), |d| d.child(icon(icons::BRANCH, 0.95, c("accent-soft"))))
            .child(one_line(f.name.clone()).font_weight(FontWeight::BOLD))
            .when(f.total > 0, |d| d.child(div().flex_none().text_color(c("txt3")).text_size(em(0.9)).child(f.total.to_string())))
            .when(f.pinned, |d| d.child(div().id("pinned").aria_label(t("chats.pin.aria")).child(icon(icons::PIN, 0.95, ca("accent", 0.8)))))
            .when(f.term_count > 0, |d| {
                d.child(div().flex().flex_none().items_center().gap(em(0.2)).text_color(c("txt3")).text_size(em(0.9)).child(icon(icons::TERMINAL, 0.95, c("txt3"))).child(f.term_count.to_string()))
            })
            .child(div().flex_1())
            .when_some(f.worktree.as_ref().filter(|w| !w.state.text.is_empty()), |d, w| {
                d.child(changes(&w.state.text).flex_none().text_color(c("txt3")).text_size(em(0.9)))
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(em(0.15))
                    .opacity(0.45)
                    .group_hover(group.clone(), |s| s.opacity(1.0))
                    .child(ui::icon_button("folder-archive", icons::ARCHIVE, t("chats.folder.archive.title")).size(em(1.9)).invisible().group_hover(group, |s| s.visible()).on_click(cx.listener(
                        move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.edit(cx, |m| m.set_folder(&archive, true));
                        },
                    )))
                    .when(!f.gone, |d| {
                        d.child(ui::icon_button_in("folder-new", icons::PLUS, t("chats.folder.new"), c("accent")).size(em(1.9)).on_click(cx.listener(move |_, _, _, cx| {
                            cx.stop_propagation();
                            cx.emit(ChatsEvent::NewTerminal(new.clone()));
                        })))
                    }),
            );
        let more = (f.more > 0).then(|| {
            let key = f.key.clone();
            div()
                .id(SharedString::from(format!("more-{key}")))
                .relative()
                .children(self.ring(&Stop::More(key.clone())))
                .pl(em(2.6))
                .py(em(0.35))
                .text_color(c("txt3"))
                .text_size(em(0.9))
                .cursor_pointer()
                .hover(|s| s.text_color(c("hi")))
                .child(view::more_text(f.more))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.page.expanded.insert(key.clone());
                    this.rebuild(cx);
                }))
        });
        let empty = f.empty.then(|| {
            let cwd = f.cwd.clone();
            div()
                .flex()
                .gap(em(0.4))
                .pl(em(1.3))
                .py(em(0.35))
                .text_color(c("dim"))
                .text_size(em(0.95))
                .child(t("chats.empty.text"))
                .child(
                    div()
                        .id(SharedString::from(format!("empty-{cwd}")))
                        .cursor_pointer()
                        .underline()
                        .text_color(c("accent-soft"))
                        .child(t("chats.empty.btn"))
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(ChatsEvent::NewTerminal(cwd.clone())))),
                )
        });
        div()
            .flex()
            .flex_col()
            .gap(cpx(1.0))
            .child(strip)
            .children(f.terms.iter().map(|t| self.term_row(t, cx)))
            .children(f.items.iter().map(|r| self.row(r, cx)))
            .children(more)
            .children(empty)
    }

    /// Where the saved chats begin: a label with "Hide ⌘B", or one wide button while they are folded.
    pub(super) fn fold_bar(&self, cx: &Context<Self>) -> impl IntoElement {
        let key = self.hub.read(cx).list.chats_key.clone();
        let shut = !self.saved_shown;
        let label = if shut { tp("chats.fold.show", &[("count", &self.list.saved.to_string())]) } else { t("chats.fold.hideAria") };
        let hint = format!("{}{}", t(if shut { "chats.fold.title.show" } else { "chats.fold.title.hide" }), if key.is_empty() { String::new() } else { format!(" ({key})") });
        let bar = div().id("fold-bar").relative().children(self.ring(&Stop::Fold)).cursor_pointer().aria_label(label).tooltip(ui::tip(hint)).on_click(cx.listener(|this, _, _, cx| this.toggle_saved(cx)));
        if self.saved_shown {
            return bar
                .flex()
                .items_center()
                .gap(em(0.6))
                .pt(em(0.9))
                .pb(em(0.35))
                .pl(em(0.5))
                .child(div().flex_none().text_color(c("txt3")).text_size(em(0.78)).font_weight(FontWeight::BOLD).child(ui::shape::upper(&t("chats.fold.saved"))))
                .child(div().flex_none().text_color(c("dim")).text_size(em(0.78)).child(self.list.saved.to_string()))
                .child(div().flex_1().h(cpx(1.0)).bg(ui::hair()))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        // `.pill`: text at .84 of the list's, a 2.1 em height and .4 / .55 / .45 em of that.
                        .gap(em(0.4 * 0.84))
                        .h(em(2.1 * 0.84))
                        .pl(em(0.55 * 0.84))
                        .pr(em(0.45 * 0.84))
                        .border_1()
                        .border_color(ca("accent", 0.5))
                        .rounded(em(0.4 * 0.84))
                        .bg(ca("accent", 0.1))
                        .text_color(c("accent-soft"))
                        .text_size(em(0.84))
                        .font_weight(FontWeight::BOLD)
                        .hover(|s| s.border_color(c("accent")).bg(ca("accent", 0.22)).text_color(c("hi")))
                        .child(icon(icons::CHEVRON_UP, 0.9, c("accent-soft")))
                        .child(t("chats.fold.hide"))
                        .when(!key.is_empty(), |d| {
                            d.child(
                                div()
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .justify_center()
                                    .h(em(1.55 * 0.84 * 0.88))
                                    .px(em(0.4 * 0.84 * 0.88))
                                    .border_1()
                                    .border_b_2()
                                    .border_color(ca("accent-soft", 0.45))
                                    .rounded(em(0.3 * 0.84 * 0.88))
                                    .bg(black().opacity(0.25))
                                    .text_color(c("txt2"))
                                    .text_size(em(0.84 * 0.88))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(key),
                            )
                        }),
                );
        }
        bar.flex()
            .items_center()
            .gap(em(0.75))
            .min_h(em(3.6))
            .mt(em(0.8))
            .px(em(0.65))
            .border_1()
            .border_color(ca("accent", 0.55))
            .rounded(em(0.5))
            .bg(linear_gradient(90.0, linear_color_stop(ca("accent", 0.22), 0.0), linear_color_stop(ca("accent", 0.06), 1.0)))
            .hover(|s| s.border_color(c("accent")))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(em(2.2))
                    .rounded_full()
                    .border_1()
                    .border_color(ca("accent", 0.75))
                    .bg(ca("accent", 0.18))
                    .child(icon(icons::CHEVRON_DOWN, 1.0, c("accent-pale"))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(one_line(tp("chats.fold.show", &[("count", &self.list.saved.to_string())])).font_weight(FontWeight::BOLD).text_color(c("accent-pale")))
                    .child(one_line(t("chats.fold.sub")).text_color(c("txt3")).text_size(em(0.9))),
            )
            .when(!key.is_empty(), |d| d.child(kbd(key)))
    }

    pub(super) fn bulk_bar(&self, cx: &Context<Self>) -> impl IntoElement {
        let button = |id: &'static str, text: String| div().id(id).flex().items_center().h(em(1.9)).px(em(0.7)).rounded(em(0.3)).border_1().cursor_pointer().font_weight(FontWeight::SEMIBOLD).child(text);
        div()
            .flex()
            .items_center()
            .gap(em(0.6))
            .mt(em(0.5))
            .pl(em(0.4))
            .text_color(c("accent-soft"))
            .font_weight(FontWeight::SEMIBOLD)
            .child(self.list.picked_text.clone())
            .child(div().flex_1())
            .child(button("bulk-archive", t("chats.bulk.archive")).border_color(c("accent")).bg(c("accent")).text_color(c("ink")).on_click(cx.listener(|this, _, _, cx| {
                this.edit(cx, |m| if m.selected_folders.is_empty() { m.archive_picked() } else { m.set_selected_folders(true) });
            })))
            .child(button("bulk-delete", t("chats.bulk.delete")).tooltip(ui::tip(t("chats.bulk.delete.title"))).border_color(c("red")).text_color(c("red")).on_click(cx.listener(|this, _, _, cx| {
                let model = &this.hub.read(cx).chats;
                let ids = if model.selected_folders.is_empty() { model.selected_chats.iter().cloned().collect() } else { model.chats_in_folders(&model.selected_folders) };
                cx.emit(ChatsEvent::Delete(ids));
            })))
            .child(ui::icon_button("bulk-clear", icons::CLOSE, t("chats.bulk.clear")).size(em(1.9)).on_click(cx.listener(|this, _, _, cx| {
                this.edit(cx, |m| m.clear_picked());
            })))
    }

    pub(super) fn search_field(&self, cx: &Context<Self>) -> impl IntoElement {
        let typed = !self.page.query.is_empty();
        div()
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
            .child(ui::field_around(
                Some(icon(icons::FIND, 1.1, c("txt3")).into_any_element()),
                Input::new(&self.search),
                Some(if typed {
                    // `.x`: 1.6 em, shown while something is typed.
                    ui::icon_button("chats-clear", icons::CLOSE, t("chats.search.clear"))
                        .size(em(1.6))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.clear_search(cx);
                            this.search.update(cx, |s, cx| s.focus(window, cx));
                        }))
                        .into_any_element()
                } else {
                    div().flex_none().text_color(c("dim")).text_size(em(0.85)).child(if cfg!(target_os = "macos") { "\u{2318}F" } else { "Ctrl+F" }).into_any_element()
                }),
            ))
    }

    pub(super) fn blank(&self, cx: &Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(em(0.5))
            .pt(em(2.2))
            .px(em(1.0))
            .text_center()
            .child(icon(icons::HEX_OUTLINE, 3.0, c("accent")))
            .child(div().mt(em(0.6)).text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(em(1.35)).child(t("chats.blank.title")))
            .child(div().text_color(c("txt2")).child(t("chats.blank.text")))
            .child(
                div()
                    .id("blank-open")
                    .mt(em(0.6))
                    .px(em(1.1))
                    .py(em(0.55))
                    .border_1()
                    .border_color(ca("accent", 0.45))
                    .rounded(em(0.35))
                    .bg(ca("accent", 0.1))
                    .text_color(c("accent-soft"))
                    .cursor_pointer()
                    .hover(|s| s.border_color(c("accent")).text_color(c("hi")))
                    .child(t("chats.blank.btn"))
                    .on_click(cx.listener(|this, _, _, cx| this.open_folder(cx))),
            )
    }
}

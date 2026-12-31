//! The panel as it is drawn: picture, name, links, the badge, and the page around them.
use super::*;

/// Over the picture of the page while it is edited: one dropped there is taken.
pub fn drop_here(edit: Entity<Edit>, radius: f32) -> impl IntoElement {
    div()
        .id("pe-over")
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .p(u(8.0))
        .rounded(u(radius))
        .border_2()
        .border_dashed()
        .border_color(c("accent"))
        .bg(ca("ink", 0.86))
        .text_color(c("hi"))
        .font_weight(FontWeight::SEMIBOLD)
        .when(hand::own(), |d| d.border_1().border_color(c("amber")).bg(c("bg")).text_color(c("amber")).font_weight(FontWeight::BOLD))
        .font_family(sans())
        .text_size(u(13.0))
        .line_height(u(18.0))
        .text_center()
        .opacity(0.0)
        // It lights up only for what it takes.
        .drag_over::<ExternalPaths>(|s, paths, _, _| if paths.paths().iter().any(|p| picture_name(p)) { s.opacity(1.0) } else { s })
        .on_drop(move |paths: &ExternalPaths, window, cx| edit.update(cx, |e, cx| e.dropped(paths, window, cx)))
        .child(t("profile.dropPicture"))
}

/// Whether a file's name is a picture's (or says nothing).
fn picture_name(path: &std::path::Path) -> bool {
    const KINDS: [&str; 11] = ["png", "jpg", "jpeg", "webp", "gif", "heic", "heif", "bmp", "tif", "tiff", "avif"];
    path.extension().is_none_or(|e| KINDS.contains(&e.to_string_lossy().to_lowercase().as_str()))
}

/// A site's sign in its place, 16 px wide.
fn sign(mark: Svg) -> Div {
    div().flex().flex_none().items_center().justify_center().size(u(16.0)).child(mark)
}

impl Render for Edit {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Until the name was typed, the saved one shows.
        let can = self.takes();
        let signin: Option<Div> = (!can).then(|| {
            if self.signed_in() {
                div().py(u(16.0)).text_color(c("txt2")).child(t("profile.edit.noServer"))
            } else {
                div().flex().flex_col().items_start().gap(u(12.0)).py(u(16.0)).child(div().text_color(c("txt2")).child(t("profile.edit.signInNote"))).child(button("pe-signin", t("profile.edit.signIn"), Kind::Main, true).track_focus(&self.first).on_click(|_, window, cx| orbiterm_ui_settings::open_settings(Some("account"), window, cx)))
            }
        });
        let sec = |first: bool, d: Div| d.py(u(16.0)).when(!first, |d| if hand::own() { d.relative().children(hand::parting()) } else { d.border_t_1().border_color(hair()) });
        let (idle, dirty) = (!self.d.busy, self.dirty(cx));
        let save = tall(button("pe-save", t(if idle { "common.save" } else { "profile.edit.saving" }), Kind::Main, idle && dirty)).when(idle && dirty, |b| b.on_click(cx.listener(|this, _, window, cx| this.save(window, cx))));
        let cancel = tall(button("pe-cancel", t("common.cancel"), Kind::Plain, idle)).when(idle, |b| b.on_click(cx.listener(|this, _, window, cx| this.close(false, window, cx))));
        let ask = self.ask.then(|| self.ask_first(cx));
        div()
            .id("pe")
            .track_focus(&self.focus)
            .key_context("ProfileEdit")
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.escape(window, cx);
                }
            }))
            // A field with the keys says it with its own action.
            .on_action(cx.listener(|this, _: &gpui_base::input::Escape, window, cx| this.escape(window, cx)))
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .w(u(360.0))
            .h_full()
            .min_h_0()
            .rounded(u(4.0))
            .map(|d| if hand::own() { framed(d) } else { d.border_1().border_color(line()).bg(c("panel")) })
            .text_color(c("txt"))
            .font_family(sans())
            .text_size(u(13.0))
            .line_height(u(18.0))
            .when(hand::own(), |d| d.child(own_title(hand::window_close("pe-x").role(Role::Button).aria_label(t("common.close")).tab_index(0).tooltip(tip(t("profile.edit.closeEsc"))).on_click(cx.listener(|this, _, window, cx| this.close(false, window, cx))))))
            .when(!hand::own(), |d| d.child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .h(u(48.0))
                    .pl(u(20.0))
                    .pr(u(12.0))
                    .border_b_1()
                    .border_color(hair())
                    .child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(u(15.0)).line_height(u(20.0)).child(t("profile.edit")))
                    .child(cross("pe-x", t("common.close"), t("profile.edit.closeEsc"), false).on_click(cx.listener(|this, _, window, cx| this.close(false, window, cx)))),
            ))
            .child(
                div()
                    .id("pe-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .scroll_bar(orbiterm_ui::scroll::thin())
                    .track_scroll(&self.scroll)
                    .px(u(20.0))
                    .pt(u(4.0))
                    .pb(u(24.0))
                    .children(signin)
                    .when(can, |d| d.child(sec(true, div().child(section_head(t("profile.edit.picture"))).child(self.picture(window, cx)))))
                    .child(sec(!can, div().child(section_head(t("profile.edit.name"))).child(self.name(window, cx))))
                    .when(can, |d| d.child(sec(false, self.links(window, cx))))
                    .when(can, |d| d.child(sec(false, div().child(section_head(t("profile.edit.badge"))).child(self.badge_pick(cx))))),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_end()
                    .gap(u(8.0))
                    .px(u(20.0))
                    .py(u(12.0))
                    .map(|d| if hand::own() { d.relative().children(hand::parting()) } else { d.border_t_1().border_color(hair()).bg(hand::well(0.2)) })
                    .child(small().flex_1().min_w_0().text_color(if self.d.busy { c("txt3") } else { err_ink() }).child(self.d.status.clone()))
                    .child(cancel)
                    .child(save),
            )
            .children(ask)
            .with_animation("pe-in", Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()), |d, k| d.opacity(k).left(u(24.0 * (1.0 - k))))
    }
}

/// The panel's frame in the two themes: the title stands in its upper line, or the whole is one box.
fn framed<E: Styled + ParentElement>(panel: E) -> E {
    if hand::blocks() { panel.border_1().border_color(line()).bg(hand::page_box()) } else { panel.child(Column { high: 48.0, ..Column::of_page(hand::on()) }.frame()) }
}

fn own_title(close: Stateful<Div>) -> Div {
    let name = orbiterm_ui::shape::spaced(&common::upper(&t("profile.edit")), if hand::blocks() { 0.14 } else { 0.04 }).flex_none();
    let row = div().flex().flex_none().items_center().gap(u(8.0)).h(u(48.0)).text_color(hand::heading(c("hi"))).font_weight(FontWeight::BOLD);
    if hand::blocks() {
        return row.pl(u(20.0)).pr(u(14.0)).child(name).child(div().flex_1()).child(close);
    }
    let stroke = || div().h(px(1.0)).bg(line());
    row.child(stroke().flex_none().w(u(12.0))).child(name).child(stroke().flex_1()).child(close).child(stroke().flex_none().w(u(6.0)))
}

impl Edit {
    /// Over the panel: throw the changes away, or go on.
    fn ask_first(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p(u(20.0))
            .bg(if hand::own() { ca("deep", 0.7) } else { ca("surface", 0.78) })
            .occlude()
            .child(
                div()
                    .w_full()
                    .p(u(20.0))
                    .rounded(u(6.0))
                    .border_1()
                    .border_color(line())
                    .bg(c("panel"))
                    .shadow(vec![BoxShadow { offset: point(px(0.0), px(16.0)), ..light(black().opacity(0.6), 40.0) }])
                    .as_sheet(line())
                    .child(div().text_color(hand::heading(c("hi"))).font_weight(FontWeight::BOLD).text_size(u(hand::either(15.0, 13.0))).line_height(u(20.0)).child(t("profile.edit.discard.title")))
                    .child(div().mt(u(6.0)).mb(u(16.0)).text_color(c("txt2")).child(t("profile.edit.discard.body")))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .justify_end()
                            .gap(u(8.0))
                            .child(tall(button("pe-keep", t("profile.edit.discard.keep"), Kind::Plain, true)).track_focus(&self.keep).on_click(cx.listener(|this, _, window, cx| this.keep(window, cx))))
                            .child(tall(button("pe-discard", t("profile.edit.discard.go"), Kind::Danger, true)).on_click(cx.listener(|this, _, _, cx| {
                                this.ask = false;
                                this.done(cx)
                            }))),
                    ),
            )
            .map(|d| if hand::own() { d.into_any_element() } else { d.backdrop(4.0, 1.0, px(0.0)).into_any_element() })
    }

    /// The picture of the page as it will be, or the name's first letter on the rank's colour.
    fn square(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        const SIDE: f32 = 72.0;
        let (look, rc) = (self.look(), self.who.rc);
        let shown = look.picture.or_else(|| look.avatar_url.as_deref().and_then(|u| orbiterm_ui::pictures::picture(u, (SIDE * 4.0) as u32, cx)));
        let square = div().relative().flex_none().size(u(SIDE)).rounded(u(2.0)).shadow(vec![BoxShadow { spread_radius: px(1.0), ..light(rc.opacity(0.7), 0.0) }]);
        if let Some(picture) = shown {
            return square.child(img(picture).size_full().rounded(u(2.0)).object_fit(ObjectFit::Cover));
        }
        let letter = self.who.name.trim().chars().next().map_or("?".to_owned(), |l| l.to_uppercase().to_string());
        let k = u(1.0).to_pixels(window.rem_size()).as_f32();
        let style = || Look { family: sans(), size: 32.0 * k, weight: FontWeight::BOLD, apart: 0.0, tall: 1.0, shades: if hand::own() { Vec::new() } else { vec![Shade { down: 2.0 * k, blur: 8.0 * k, color: black().opacity(0.45) }] }, blur: 0.0, fine: 1.0 };
        let words = self.letter.words(("letter", 0), &[(letter, c("hi"))], style, 32.0 * k, window);
        square
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .bg(if hand::own() { rc.opacity(0.22).into() } else { linear_gradient(135.0, linear_color_stop(rc.opacity(0.6), 0.0), linear_color_stop(rc.opacity(0.2), 1.0)) })
            .child(words.view(Pose::default()))
    }

    pub(super) fn picture(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let own = match (&self.d.pic, &self.account) {
            (Pic::Same, Some(a)) => a.avatar_custom,
            (Pic::Remove, _) => false,
            _ => true,
        };
        let (pic, idle) = (self.square(window, cx), !self.d.busy);
        let github = self.account.as_ref().is_some_and(|a| a.github.is_some());
        let this2 = cx.weak_entity();
        let choose = button("pe-choose", t("profile.edit.choose"), Kind::Plain, idle).track_focus(&self.first).when(idle, |b| b.on_click(cx.listener(|e, _, window, cx| e.choose(window, cx))));
        let remove = own.then(|| {
            let b = button("pe-remove", if github { t("profile.edit.useGithub") } else { t("common.remove") }, Kind::Plain, idle);
            if !idle {
                return b;
            }
            b.on_click(move |_, _, cx| {
                let _ = this2.update(cx, |e, cx| {
                    e.d.pic = if e.account.as_ref().is_some_and(|a| a.avatar_custom) { Pic::Remove } else { Pic::Same };
                    e.d.small = false;
                    e.d.pic_err.clear();
                    e.changed(cx);
                });
            })
        });
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap(u(16.0))
                    .p(u(12.0))
                    .border_1()
                    .border_color(if hand::own() { hair() } else { hand::rim(0.3) })
                    .border_dashed()
                    .rounded(u(4.0))
                    .bg(hand::well(0.2))
                    .child(pic)
                    .child(div().flex().flex_col().gap(u(8.0)).child(div().text_color(c("txt2")).child(t("profile.edit.drop"))).child(div().flex().flex_wrap().gap(u(8.0)).child(choose).children(remove)))
                    .child(drop_here(cx.entity(), 4.0)),
            )
            .child(hint(t("profile.edit.formats")))
            .when(!self.d.pic_err.is_empty(), |d| d.child(warn_line(self.d.pic_err.clone(), err_ink())))
            .when(self.d.pic_err.is_empty() && self.d.small, |d| d.child(warn_line(t("profile.edit.small"), c("amber"))))
    }

    pub(super) fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.crop.is_some() {
        } else if self.ask {
            self.keep(window, cx);
        } else {
            self.close(false, window, cx);
        }
    }

    pub(super) fn name(&self, window: &Window, cx: &App) -> Div {
        let shown = self.name_in.read(cx).value().chars().count();
        div()
            .flex()
            .flex_col()
            .child(label(t("profile.edit.hackerName")))
            .child(
                field(self.name_in.focus_handle(cx).is_focused(window), !self.d.name_err.is_empty())
                    .child(div().flex_1().min_w_0().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).text_size(u(14.0)).relative().child(Input::new(&self.name_in)).when(self.d.busy, |d| d.opacity(0.6).child(div().absolute().inset_0().occlude())))
                    .child(div().id("pe-tag").flex_none().text_color(c("txt3")).font_family(mono()).tooltip(tip(t("profile.edit.tagTitle"))).child(self.who.tag.clone()))
                    .child(div().flex_none().pr(u(6.0)).text_color(c("txt3")).font_family(mono()).text_size(u(11.0)).line_height(u(16.0)).child(format!("{shown}/{}", account::NAME_MAX))),
            )
            .when(!self.d.name_err.is_empty(), |d| d.child(warn_line(self.d.name_err.clone(), err_ink())))
            .child(hint(t("profile.edit.nameHint")))
    }

    pub(super) fn links(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let ids: Vec<&'static Site> = SITES.iter().filter(|s| self.d.links.contains_key(s.id)).collect();
        let full = ids.len() >= SITES.len();
        let rows: Vec<Div> = ids.iter().map(|s| self.link_row(s, cx)).collect();
        let github = self.account.as_ref().and_then(|a| a.github.clone()).filter(|_| !self.d.links.contains_key("github") && !self.d.no_suggest).and_then(|g| normalize("github", &g));
        let raw = self.add_in.read(cx).value().to_string();
        let det = detect(&raw);
        let glyph = match &det {
            Some(Detect::Ok { id, .. }) | Some(Detect::Error { id: Some(id), .. }) => site(id).map(|s| s.glyph).unwrap_or(LINK_SVG),
            _ => LINK_SVG,
        };
        let known = matches!(&det, Some(Detect::Ok { .. }) | Some(Detect::Error { id: Some(_), .. }));
        let (live, bad) = self.live_link(det.as_ref(), &raw, cx);
        let this = cx.weak_entity();
        let able = det.is_some() && !self.d.busy;
        let add = button("pe-add", t("profile.edit.add"), Kind::Plain, able);
        let add = if !able {
            add
        } else {
            add.on_click(move |_, window, cx| {
                let _ = this.update(cx, |e, cx| {
                    e.add_typed(window, cx);
                });
            })
        };
        div()
            .flex()
            .flex_col()
            .child(section_head(tp("profile.edit.linksCount", &[("n", &ids.len().to_string()), ("max", &SITES.len().to_string())])))
            .when(!ids.is_empty(), |d| d.child(div().flex().flex_col().gap(u(hand::either(4.0, 0.0))).mb(u(12.0)).children(rows)))
            .when(!self.d.link_err.is_empty(), |d| d.child(warn_line(self.d.link_err.clone(), err_ink())))
            .children(github.map(|gh| Self::own_github(gh, cx)))
            .when(!full, |d| {
                d.child(label(t("profile.edit.addLink"))).child(
                    field(self.add_in.focus_handle(cx).is_focused(window), bad)
                        .child(sign(mark(glyph, 15.0, if known { c("accent-soft") } else { c("txt3") }).transition(orbiterm_ui::motion::ms(120))))
                        .child(div().flex_1().min_w_0().text_color(c("hi")).child(Input::new(&self.add_in)))
                        .child(add),
                )
                .children(live.map(|l| div().mt(u(6.0)).child(l)))
                .child(hint(t("profile.edit.addHint")))
            })
            .when(full, |d| d.child(hint(tp("profile.edit.full", &[("max", &SITES.len().to_string())]))))
            .child(hint(t("profile.edit.privacy")).mt(u(12.0)))
    }

    /// One of the links there are, with the cross that takes it away.
    fn link_row(&self, s: &'static Site, cx: &mut Context<Self>) -> Div {
        let url = self.d.links[s.id].clone();
        let id = s.id;
        let own = hand::own();
        let (site_ink, address_ink) = if own { (c("txt3"), c("sky")) } else { (c("txt2"), c("hi")) };
        let (weight, size) = if own { (FontWeight::NORMAL, 12.5) } else { (FontWeight::SEMIBOLD, 13.0) };
        div()
            .flex()
            .items_center()
            .gap(u(10.0))
            .min_h(u(40.0))
            .pl(u(10.0))
            .pr(u(4.0))
            .rounded(u(4.0))
            .border_1()
            .border_color(hand::rim(0.16))
            .bg(hand::well(0.22))
            .when(own, |d| d.relative().min_h(u(42.0)).pl(u(4.0)).pr_0().border_0().hover(|s| s.bg(hand::touch(0.0))).child(hand::dashes().absolute().bottom_0().left_0().right_0()))
            .child(sign(if own { icon(s.glyph, 12.0 / 12.5, c("txt2")) } else { mark(s.glyph, 15.0, c("accent-soft")) }))
            .child(div().flex().flex_col().flex_1().min_w_0().child(div().text_color(site_ink).font_weight(weight).text_size(u(11.0)).line_height(u(14.0)).child(s.label)).child(div().id(SharedString::from(format!("pe-url-{id}"))).overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(address_ink).text_size(u(size)).tooltip(tip(url.clone())).child(short_text(s.id, &url))))
            .child(
                cross(SharedString::from(format!("pe-del-{id}")), tp("profile.edit.removeLink", &[("site", s.label)]), t("common.remove"), true).on_click(cx.listener(move |this, _, window, cx| {
                    if this.d.busy {
                        return;
                    }
                    this.d.links.remove(id);
                    if id == "github" {
                        this.d.no_suggest = true;
                    }
                    this.add_in.update(cx, |i, cx| i.focus(window, cx));
                    this.changed(cx);
                })),
            )
    }

    /// What is being typed, said live: the site it is, or the ones a bare name could be; and whether it is wrong.
    fn live_link(&self, det: Option<&Detect>, raw: &str, cx: &mut Context<Self>) -> (Option<Div>, bool) {
        let mut bad = false;
        let live: Option<Div> = match det {
            Some(Detect::Names(names)) if !names.is_empty() => Some(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(u(6.0))
                    .child(small().mr(u(2.0)).text_color(c("txt2")).child(t("profile.edit.whichSite")))
                    .children(names.iter().map(|id| {
                        let s = site(id).unwrap();
                        let (id, raw) = (s.id, raw.to_owned());
                        div()
                            .id(SharedString::from(format!("pe-site-{id}")))
                            .flex()
                            .items_center()
                            .gap(u(6.0))
                            .h(u(28.0))
                            .px(u(10.0))
                            .rounded(u(14.0))
                            .border_1()
                            .border_color(hand::rim(0.4))
                            .cursor(pointer())
                            .text_size(u(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .when(hand::own(), |d| d.border_color(transparent_black()).text_color(c("txt2")).text_size(u(12.5)).font_weight(FontWeight::BOLD).as_key())
                            .role(Role::Button)
                            .tab_index(0)
                            .focus_visible(|s| s.shadow(vec![common::around(c("accent"))]))
                            .hover(|d| if hand::own() { d.as_key_over() } else { d.border_color(c("accent")).bg(hand::touch(0.14)).text_color(c("hi")) })
                            .aria_label(s.label)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if let Some(url) = normalize(id, &raw).filter(|u| !u.is_empty()) {
                                    this.put(id, url, cx);
                                    this.add_in.update(cx, |i, cx| i.set_value("", window, cx));
                                    this.add_in.update(cx, |i, cx| i.focus(window, cx));
                                }
                            }))
                            .child(if hand::own() { icon(s.glyph, 12.0 / 12.5, c("txt2")) } else { mark(s.glyph, 13.0, c("accent-soft")) })
                            .child(s.label)
                    })),
            ),
            Some(Detect::Names(_)) if self.d.show_err => {
                bad = true;
                Some(warn_line(tp("profile.edit.notLink", &[("fix", SITES[0].fix)]), err_ink()))
            }
            Some(Detect::Error { text, id }) => {
                if self.d.show_err {
                    bad = true;
                    Some(warn_line(text.clone(), err_ink()))
                } else {
                    id.and_then(site).map(|s| small().text_color(c("accent-soft")).font_weight(FontWeight::SEMIBOLD).child(s.label))
                }
            }
            Some(Detect::Ok { id, url }) => {
                let s = site(id).unwrap();
                let had = self.d.links.get(id);
                Some(
                    small()
                        .flex()
                        .flex_col()
                        .text_color(c("txt2"))
                        .child(div().flex().gap(u(4.0)).child(div().text_color(c(hand::either("accent-soft", "accent"))).font_weight(FontWeight::SEMIBOLD).child(s.label)).child(format!("· {}", t("profile.edit.pressReturn"))))
                        .when(had == Some(url), |d| d.child(div().text_color(c("amber")).child(t("profile.edit.already"))))
                        .when(had.is_some() && had != Some(url), |d| d.child(div().text_color(c("amber")).child(tp("profile.edit.replaces", &[("site", s.label)])))),
                )
            }
            _ => None,
        };
        (live, bad)
    }

    /// The account's own GitHub, offered as a link.
    fn own_github(gh: String, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .gap(u(8.0))
            .mb(u(12.0))
            .p(u(8.0))
            .pl(u(10.0))
            .rounded(u(4.0))
            .border_1()
            .border_color(hand::rim(0.3))
            .bg(hand::wash(0.06))
            .when(hand::own(), |d| d.border_dashed().border_color(c("accent")).bg(transparent_black()))
            .text_color(c("txt2"))
            .child(sign(mark(GITHUB_SVG, 15.0, c("accent-soft"))))
            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(common::rich(&tp("profile.edit.suggest", &[("url", gh.trim_start_matches("https://"))]), FontWeight::SEMIBOLD)))
            .child(button("pe-suggest", t("profile.edit.add"), Kind::Plain, true).on_click(cx.listener(move |this, _, _, cx| this.put("github", gh.clone(), cx))))
    }

    pub(super) fn badge_pick(&self, cx: &mut Context<Self>) -> Div {
        let Some(m) = self.store.read(cx).mine().cloned() else { return hint(t("common.loading")) };
        let mut list: Vec<&Value> = common::list(&m, "badges").iter().filter(|b| common::int(b, "tier") > 0).collect();
        list.sort_by(|a, b| common::n(a, "rare").partial_cmp(&common::n(b, "rare")).unwrap_or(std::cmp::Ordering::Equal));
        if list.is_empty() {
            return hint(t("profile.edit.noBadges"));
        }
        let cur = self.d.featured.clone().unwrap_or_else(|| self.saved_featured(cx));
        let mut cells: Vec<AnyElement> = Vec::new();
        let opt = |id: String, art: AnyElement, name: String, selected: bool, cx: &mut Context<Self>| {
            let pick = id.clone();
            div()
                .id(SharedString::from(format!("pe-bdg-{id}")))
                .flex()
                .flex_col()
                .items_center()
                .gap(u(4.0))
                .min_w_0()
                .min_h(u(64.0))
                .pt(u(8.0))
                .pb(u(6.0))
                .px(u(4.0))
                .rounded(u(4.0))
                .border_1()
                .cursor(pointer())
                .text_size(u(11.0))
                .line_height(u(14.0))
                .font_weight(FontWeight::MEDIUM)
                .role(Role::RadioButton)
                .aria_label(name.clone())
                .aria_toggled(if selected { Toggled::True } else { Toggled::False })
                .tooltip(tip(name.clone()))
                // One stop for Tab: the arrows go on from there.
                .when(selected, |d| d.track_focus(&self.badge_focus).tab_index(0).focus_visible(|s| s.border_color(c("accent-pale"))))
                .map(|d| if hand::own() {
                    if selected { d.border_color(hand::on()).bg(hand::pick(0.0)).text_color(hand::on()) } else { d.border_color(transparent_black()).text_color(c("txt2")).hover(|s| s.border_color(hair()).bg(hand::touch(0.0)).text_color(hand::on())) }
                } else if selected { d.border_color(c("accent")).bg(hand::pick(0.16)).text_color(c("hi")).shadow(vec![common::inner(2.0, 0.0, c("accent"))]) } else { d.border_color(hand::rim(0.16)).bg(hand::well(0.22)).text_color(c("txt2")).hover(|s| s.border_color(hand::rim(0.5)).text_color(c("hi"))) })
                .on_click(cx.listener(move |this, _, _, cx| this.pick_badge((!pick.is_empty()).then(|| pick.clone()), cx)))
                .child(art)
                .child(div().max_w_full().overflow_hidden().text_ellipsis().whitespace_nowrap().child(name))
                .into_any_element()
        };
        cells.push(opt(String::new(), div().size(u(30.0)).rounded_full().border(px(hand::either(1.5, 1.0))).border_dashed().border_color(if hand::own() { c("txt3") } else { hand::rim(0.45) }).into_any_element(), t("profile.edit.noneBadge"), cur.is_none(), cx));
        let mut ids: Vec<Option<String>> = vec![None];
        for b in list {
            let id = common::s(b, "id");
            ids.push(Some(id.clone()));
            let art = crate::badge_art::view(&id, common::int(b, "tier"), 30.0 / 12.5, cx).into_any_element();
            let name = crate::badge_art::name(&id, &common::s(b, "name"), cx);
            cells.push(opt(id.clone(), art, name, cur.as_deref() == Some(id.as_str()), cx));
        }
        let at = ids.iter().position(|i| *i == cur).unwrap_or(0);
        let grid = div()
            .id("pe-badges")
            .grid()
            .grid_cols(4)
            .gap(u(hand::either(6.0, 4.0)))
            .role(Role::RadioGroup)
            .aria_label(t("profile.edit.badge"))
            .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                let to = match ev.keystroke.key.as_str() {
                    "right" | "down" => (at + 1) % ids.len(),
                    "left" | "up" => (at + ids.len() - 1) % ids.len(),
                    _ => return,
                };
                cx.stop_propagation();
                this.pick_badge(ids[to].clone(), cx);
                window.focus(&this.badge_focus, cx);
            }))
            .children(cells);
        div().flex().flex_col().child(grid).child(hint(t("profile.edit.badgeHint")))
    }
}

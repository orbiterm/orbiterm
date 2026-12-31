//! The list, when a folder has several env files, and the states without a file.
use super::*;

/// How large a text is: the Mac's in points, Windows' in rem.
fn size(mac: f32, win: f32) -> Rems {
    if cfg!(windows) { r(win) } else { u(mac) }
}

/// Words said beside something: `usual` elsewhere, the quiet one of the themes with their own hand.
pub(super) fn quiet(usual: &'static str) -> Hsla {
    c(hand::either(usual, "txt3"))
}

/// The tree a folder's files hang on, where it is drawn in lines: the last one ends it.
fn branch(last: bool) -> Div {
    let line = || div().absolute().bg(hand::tree());
    div().absolute().left(u(20.0)).top_0().bottom_0().w(u(9.0)).child(line().left_0().top_0().w(px(1.0)).map(|d| if last { d.h(relative(0.5)) } else { d.bottom_0() })).child(line().left_0().right_0().top(relative(0.5)).h(px(1.0)))
}

impl EnvEditor {
    pub(super) fn picker(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let st = &self.st;
        let mut rows: Vec<AnyElement> = Vec::new();
        for (g, group) in st.groups.iter().enumerate() {
            let name = if group.folder.is_empty() {
                let own = if st.masked { st.folder.clone() } else { self.folder.rsplit(['/', '\\']).find(|p| !p.is_empty()).unwrap_or(&self.folder).to_owned() };
                tp("env.group.thisFolder", &[("name", &own)])
            } else {
                group.shown.clone()
            };
            rows.push(
                div()
                    .id(("env-group", g))
                    .role(Role::Heading)
                    .aria_label(name.clone())
                    .flex()
                    .items_center()
                    .gap(u(6.0))
                    .px(u(14.0))
                    .pt(u(10.0))
                    .pb(u(4.0))
                    .text_size(size(10.5, 0.6875))
                    .text_color(c(hand::either("amber", "sky")))
                    .child(ic(icons::FOLDER, os(0.66, 0.75), c(hand::either("amber", "sky"))))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
                    .child(div().text_color(quiet("dim2")).child(group.files.len().to_string()))
                    .into_any_element(),
            );
            for (i, f) in group.files.iter().enumerate() {
                rows.push(self.file_row(g * 1000 + i, i + 1 == group.files.len(), f, cx));
            }
        }
        let nothing = rows.is_empty();
        let count = st.file_count.to_string();
        if st.truncated {
            let text = div().px(u(14.0)).py(size(14.0, 0.625)).text_size(size(10.0, 0.75)).text_color(quiet(os("dim2", "dim")));
            rows.push(text.child(tp("env.truncated", &[("max", &files::MAX_FILES.to_string())])).into_any_element());
        }
        let typed = if st.query.is_empty() { tp("env.filter.placeholder", &[("count", &count)]) } else { st.query.clone() };
        let color = if st.query.is_empty() { quiet(os("dim2", "dim")) } else { c("hi") };
        let filter = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(u(8.0))
            .h(size(34.0, 2.5))
            .px(u(14.0))
            .border_b_1()
            .border_color(if cfg!(windows) { hair() } else { ca("accent", 0.13) })
            .map(|d| if hand::own() { d.border_t_1().as_field().children(hand::prompt(true)) } else { d.child(ic(icons::LOOK, os(0.72, 0.8), c("dim"))) })
            .map(|d| match &self.filter {
                Some(field) => d.child(div().flex_1().min_w_0().text_size(r(0.8125)).text_color(c("hi")).child(Input::new(field))),
                None => d.child(one_line(typed).flex_1().text_size(size(11.5, 0.8125)).text_color(color)),
            })
            .child(div().flex_none().text_size(size(10.0, 0.6875)).text_color(quiet("dim2")).child(t("env.picker.hint")));
        let body = if nothing {
            centred(icons::LOOK, tp("env.noMatch", &[("query", &st.query)]), &[])
        } else {
            div().id("env-list").flex_1().min_h_0().overflow_y_scroll().scroll_bar(orbiterm_ui::scroll::light()).track_scroll(&self.list).py(u(6.0)).children(rows).into_any_element()
        };
        div().flex().flex_col().size_full().child(filter).child(body).into_any_element()
    }

    /// A file of the list, and beside it what can be done about its share.
    fn file_row(&self, n: usize, last: bool, f: &m::PickerFile, cx: &mut Context<Self>) -> AnyElement {
        let template = f.file.kind == Kind::Template;
        let own = hand::own();
        let badge = |text: String| {
            if own {
                return div().flex_none().text_size(r(0.6875)).text_color(c(if f.selected { "txt2" } else { "violet" })).child(text);
            }
            div().flex_none().px(u(5.0)).py(size(1.0, 0.0)).rounded(u(3.0)).border_1().border_color(c("dim2")).text_size(size(9.5, 0.625)).text_color(c("dim")).child(text)
        };
        let count = f.file.keys.to_string();
        let (rel, again, too, unshare) = (f.file.rel.clone(), f.file.rel.clone(), f.file.rel.clone(), f.file.rel.clone());
        let act = |id: &'static str, key: &str| btn((id, n), t(key), Look::Primary, Size::Xs);
        let shared = if f.ignored {
            Some("env.share.file.notHere")
        } else if f.shared {
            Some("env.share.file.shared")
        } else if f.can_share {
            Some("env.share.file.notShared")
        } else {
            None
        };
        let color = match own {
            true if f.selected => hand::on(),
            true => c(if template { "txt3" } else { "txt" }),
            false => if template { c("dim") } else { c("hi") },
        };
        let edge = || div().absolute().left_0().top_0().bottom_0().w(px(2.0));
        let row = div()
            .id(("env-file", n))
            .group("env-file")
            .role(Role::Button)
            .aria_label(tp(if template { "env.file.a11y.template" } else { "env.file.a11y" }, &[("name", &f.file.name), ("count", &count)]))
            .relative()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(u(hand::either(10.0, 8.0)))
            .h(u(30.0))
            .px(u(14.0))
            .when(own, |d| d.pl(u(36.0)))
            .text_size(size(11.5, 0.75))
            .cursor(shape::pointer())
            .when(f.selected && own, |d| d.as_your_row())
            .when(f.selected && !own, |d| d.bg(hand::pick(os(0.16, 0.14))).child(edge().bg(c("accent"))))
            .when((cfg!(windows) || own) && !f.selected, |d| d.hover(|s| s.bg(hand::touch(0.14))))
            .when(cfg!(windows) && !own && !f.selected, |d| d.child(edge().group_hover("env-file", |s| s.bg(c("accent")))))
            .when(own, |d| d.child(branch(last)))
            .on_click(cx.listener(move |this, _, _, _| this.model.open(&rel)))
            .when(f.can_unshare, |d| d.on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| this.file_menu(&unshare, ev.position, window, cx))))
            .child(div().flex().flex_none().justify_center().when(cfg!(not(windows)), |d| d.w(u(16.0))).child(ic(
                match f.file.kind {
                    Kind::Template => os(icons::DOC_DOTS, icons::DOC),
                    Kind::Envrc => icons::TERMINAL,
                    _ => os(icons::DOC_LINES, icons::DOC),
                },
                os(0.72, 0.875),
                if own { color } else if cfg!(windows) { c("txt") } else if template { c("dim") } else { c("accent") },
            )))
            .child(one_line(f.file.name.clone()).flex_none().max_w(relative(0.5)).font_weight(FontWeight::SEMIBOLD).text_color(color))
            .when(template, |d| d.child(badge(t("env.badge.template"))))
            .when(f.file.kind == Kind::Envrc, |d| d.child(badge(t("env.badge.direnv"))))
            .when(f.file.hard_linked, |d| d.child(badge(t("env.badge.hardLink"))))
            .children(shared.map(|k| badge(t(k))))
            .child(div().flex_1())
            .child(div().flex_none().text_color(quiet("dim")).child(kit::count("env.variables", f.file.keys)))
            .child(div().flex_none().min_w(size(74.0, hand::either(4.5, 6.5))).text_align(TextAlign::Right).text_color(quiet("dim2")).child(kit::ago(f.file.mtime)));
        let aside = |b: kit::Btn| div().flex_none().px(u(10.0)).child(b);
        div()
            .flex()
            .items_center()
            .child(row)
            .when(f.ignored, |d| d.child(aside(act("env-again", "env.share.file.syncAgain").click(cx.listener(move |this, _, _, _| this.sync.sync_here_again(&this.folder, &again))))))
            .when(f.can_share, |d| d.child(aside(act("env-too", "env.share.file.shareToo").click(cx.listener(move |this, _, _, _| this.sync.share_file(&this.folder, &too))))))
            .into_any_element()
    }

    /// A shared file's right click: stop sharing it.
    fn file_menu(&mut self, rel: &str, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let (sync, folder, rel) = (self.sync.clone(), self.folder.clone(), rel.to_owned());
        let menu = Menu::mac_system(vec![Item::new(t("env.share.file.unshare"), move |_, _| sync.unshare_file(&folder, &rel))], at, window, cx);
        let gone = cx.subscribe_in(&menu, window, |this, _, _: &DismissEvent, window, cx| {
            this.menu = None;
            this.focus.focus(window, cx);
            cx.notify();
        });
        self.menu = Some((menu, gone));
        cx.notify();
    }
}

/// A state without a file: a sign, what it is, and more about it. In the middle on the Mac, near the top on Windows.
pub(super) fn centred(svg: &'static str, text: String, more: &[&str]) -> AnyElement {
    let all = div().flex().flex_col().size_full().items_center().gap(u(8.0)).text_center().child(ic(svg, if hand::own() { 1.5 } else { os(1.375, 1.5) }, c(hand::either("dim", "amber"))));
    if cfg!(windows) {
        let line = |text: String| div().max_w(r(26.0)).child(text);
        // A title when something is told under it.
        let first = line(text).when(!more.is_empty(), |d| d.text_size(r(0.9375)).font_weight(FontWeight(650.0)).text_color(hand::heading(c("hi"))));
        return all.pt(r(2.5)).px(r(1.0)).line_height(relative(1.5)).text_color(quiet("dim")).child(first).children(more.iter().map(|k| line(t(k)))).into_any_element();
    }
    all.justify_center().p(u(24.0)).child(if hand::own() { div().font_weight(FontWeight::BOLD).text_color(hand::heading(c("txt"))).child(text) } else { div().text_color(c("txt")).child(text) }).children(more.iter().map(|k| div().text_size(u(10.5)).text_color(quiet("dim")).child(t(k)))).into_any_element()
}

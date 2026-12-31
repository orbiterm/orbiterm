//! The strip above the env view (the way back, the file, how the share is doing, Share) and the line below it.
use super::*;

/// The inside of the strip's two ways back, in rem: Windows' are a little narrower than its other buttons.
const BACK_PAD: f32 = if cfg!(windows) { 0.625 } else { 0.75 };

impl EnvEditor {
    pub(super) fn strip(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let st = &self.st;
        let editing = st.phase == Phase::Editor;
        let title = if editing { st.open_shown.clone() } else { st.folder.clone() };
        let dim = || c("txt3");
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(r(0.625))
            .h(r(2.75))
            .pl(r(0.625))
            .pr(r(0.75))
            .border_b_1()
            .border_color(hair())
            .child(btn("env-back", t("env.strip.terminal"), Look::Second, Size::Sm).pad(BACK_PAD).icon(os(icons::BACK_MAC, icons::BACK)).wide(os(Some(0.625), None)).help(t(if cfg!(windows) { "env.strip.back.w" } else { "env.strip.back.help" })).click(cx.listener(|this, _, window, cx| this.leave(window, cx))))
            .when(editing && st.has_list, |d| {
                d.child(btn("env-files", t("env.strip.files"), Look::Second, Size::Sm).pad(BACK_PAD).icon(os(icons::LIST_MAC, icons::LIST)).wide(os(Some(0.984), None)).help(t("env.strip.files.help")).click(cx.listener(|this, _, window, cx| this.back_to_list(window, cx))))
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(r(0.5))
                    .font_family(mono())
                    .text_size(r(0.8125))
                    .child(div().flex_none().font_weight(FontWeight::MEDIUM).text_color(dim()).child(t("env.editor.strip.env")))
                    .child(div().flex_none().text_color(dim()).child("\u{b7}"))
                    .child(div().min_w_0().overflow_hidden().whitespace_nowrap().map(|d| if cfg!(windows) { d.text_ellipsis() } else { d.text_ellipsis_middle() }).font_weight(FontWeight::SEMIBOLD).text_color(hand::heading(c("hi"))).child(title))
                    .when(st.dirty, |d| d.child(div().id("env-dot").flex_none().map(|d| if hand::own() { d.font_weight(FontWeight::BOLD).text_color(c("orange")).child("*") } else { d.size(r(0.4375)).rounded_full().bg(c("amber")) }).role(Role::Image).aria_label(t("env.unsaved")).tooltip(tip(t("env.unsaved"))))),
            )
            .when(st.masked, |d| {
                d.child(word("env-hidden", icons::EYE_OFF, t("env.hidden"), dim(), dim()).tooltip(tip(t("env.hidden.help"))))
            })
            .when_some(st.sync.filter(|_| editing), |d, w| {
                let (svg, icon) = match w {
                    SyncWord::Offline => (icons::OFFLINE, c("amber")),
                    SyncWord::Syncing => (icons::SYNC, c(hand::either("accent-soft", "accent"))),
                    SyncWord::Synced => (icons::CHECK, c(hand::either("accent-soft", "accent"))),
                };
                d.child(word("env-sync", svg, t(w.key()), icon, if w == SyncWord::Offline { c("amber") } else { dim() }))
            })
            .when(editing || st.phase == Phase::Picker, |d| d.child(self.share_button(cx)))
    }

    /// Share, with the pictures of who it is shared with once it is.
    fn share_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let share = &self.st.share;
        let folder = self.folder.clone();
        let open = move |window: &mut Window, cx: &mut App| crate::share_button(&folder, window, cx);
        if !share.linked {
            return share_first(open).into_any_element();
        }
        let names: Vec<String> = share.people.iter().map(|p| p.name.clone()).collect();
        let faces = kit::faces(&share.faces, 1.375, 3, if cfg!(windows) && !hand::own() { mix(c("code-bg"), c("accent"), 0.2) } else { ground() }, cx);
        div()
            .id("env-share")
            .role(Role::Button)
            .aria_label(t("env.share.button"))
            .flex()
            .flex_none()
            .items_center()
            .gap(r(0.5))
            .h(r(2.0))
            .pl(kit::less_px(0.375, 1.0))
            .pr(kit::less_px(0.75, 1.0))
            .rounded_full()
            .border_1()
            .font_family(kit::sans())
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(r(0.8125))
            .map(|d| if hand::own() { d.text_color(c("accent")).as_key() } else { d.border_color(hand::rim(0.4)).bg(hand::wash(0.12)).text_color(c("accent-pale")) })
            .cursor(shape::pointer())
            .tab_index(0)
            .focus_visible(|s| s.border_color(c("hi")))
            .map(|d| match () {
                () if hand::own() => d.hover(|s| s.as_key_over()),
                () if cfg!(windows) => d.hover(|s| s.bg(hand::touch(0.22)).border_color(hand::rim(0.7))),
                () => d.active(|s| s.bg(hand::touch(0.22))),
            })
            .tooltip(tip(tp("env.share.button.shared.help", &[("names", &names.join(", "))])))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(move |_, window, cx| open(window, cx))
            .child(faces)
            .child(t("env.share.button"))
            .into_any_element()
    }

    /// Where the cursor is, and what just happened: else what a friend changed, how the share is doing, or the hint.
    pub(super) fn status(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let st = &self.st;
        let (line, col) = self.pane.as_ref().map_or((1, 1), |p| p.0.read(cx).place());
        let lit = c(hand::either("accent-pale", "accent"));
        let (svg, text, color) = match &st.notice {
            Some(Notice::Saved) => (Some(icons::CHECK), t("env.status.saved"), c("green")),
            Some(Notice::Reloaded) => (Some(icons::AGAIN), t("env.status.reloaded"), lit),
            Some(Notice::Error(msg)) => (Some(icons::BAD), msg.render(), c("red")),
            _ => match (&st.applied, st.sync) {
                (Some(line), _) => (None, line.render(), lit),
                (None, Some(SyncWord::Offline)) => (None, t("env.share.offline"), c("amber")),
                (None, Some(SyncWord::Syncing)) => (None, t("env.share.syncing"), c("txt3")),
                _ => (None, t(&os_key("env.status.hint")), c("txt3")),
            },
        };
        let undo = svg.is_none() && st.applied.is_some();
        let said = div().id("env-said").role(Role::Label).aria_label(text.clone()).min_w_0().child(match svg {
            Some(svg) => word("env-said-word", svg, text, color, color).into_any_element(),
            None => one_line(text).text_color(color).into_any_element(),
        });
        let tail = div().flex().min_w_0().items_center().gap(r(0.5)).child(said).when(undo, |d| {
            d.child(btn("env-undo", t("env.share.undo"), Look::Second, Size::Xs).when(cfg!(windows), |b| b.icon(icons::UNDO)).click(cx.listener(|this, _, _, _| this.sync.undo_applied())))
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(r(0.75))
            .h(r(if cfg!(windows) { 2.25 } else { 2.0 }))
            .pl(r(if cfg!(windows) { 1.0 } else { 0.75 }))
            .pr(r(0.75))
            .border_t_1()
            .border_color(hair())
            .font_family(kit::sans())
            .text_size(r(0.75))
            .child(div().flex_none().text_color(c("txt3")).child(tp("env.status.cursor", &[("line", &line.to_string()), ("col", &col.to_string())])))
            .child(div().flex().flex_1().min_w_0().justify_end().child(tail))
    }
}

/// Share while nobody has it yet: the molten capsule.
fn share_first(open: impl Fn(&mut Window, &mut App) + 'static) -> Stateful<Div> {
    let ink = c("ink");
    let own = hand::own();
    div()
        .id("env-share")
        .role(Role::Button)
        .aria_label(t("env.share.button"))
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(r(0.5))
        .h(r(2.0))
        .pl(r(0.75))
        .pr(r(0.875))
        .rounded_full()
        .font_family(kit::sans())
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(r(0.8125))
        .map(|d| if own { d.border_1().as_main_key().hover(|s| s.as_main_key_over()) } else { d.bg(kit::down(c("accent-soft"), c("accent"))).text_color(ink) })
        .cursor(shape::pointer())
        .tab_index(0)
        .focus_visible(|s| s.border_1().border_color(c("hi")))
        .tooltip(tip(t("env.share.button.help")))
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(move |_, window, cx| open(window, cx))
        .map(|d| if own { d } else if cfg!(windows) { d.shadow([kit::edges(white().opacity(0.35), 0.0), vec![kit::shade(ca("accent", 0.3), 0.25, 1.0)]].concat()) } else { d.child(kit::molten_accent().rounded_full()) })
        .child(div().relative().child(if own { orbiterm_ui::picture(icons::PERSON_ADD).size(r(0.75)) } else { ic(icons::PERSON_ADD, 1.0, ink) }))
        .child(div().relative().child(t("env.share.button")))
}

/// An icon and a word or two, small.
fn word(id: &'static str, svg: &'static str, text: String, icon: Hsla, color: Hsla) -> Stateful<Div> {
    div().id(id).flex().min_w_0().flex_shrink_0().items_center().gap(r(0.375)).font_family(kit::sans()).text_size(r(0.75)).text_color(color).child(ic(svg, os(0.75, 0.8), icon)).child(one_line(text))
}

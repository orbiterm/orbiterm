//! The bands above the text that need an answer, and what was deleted.
use super::*;

impl EnvEditor {
    pub(super) fn band(&self, i: usize, b: &m::Band, cx: &mut Context<Self>) -> AnyElement {
        let act = |id: &'static str, label: String, look: Look| btn((id, i), label, look, Size::Sm);
        let (folder, sync, model) = (self.folder.clone(), self.sync.clone(), self.model.clone());
        let mut words = vec![];
        let mut actions: Vec<AnyElement> = vec![];
        let mut add = |b: kit::Btn| actions.push(b.into_any_element());
        let svg = match b.kind.clone() {
            BandKind::Offer { share, root } => {
                let (id, to) = (share.id.clone(), root.clone());
                add(act("band-go", t("env.share.offer.go"), Look::Primary).click(move |_, window, cx| link::from_offer(&id, &to, window, cx)));
                add(act("band-no", t("env.share.offer.dismiss"), Look::Second).click(move |_, _, _| sync.dismiss_offer(&share.id, &root)));
                os(icons::PEOPLE_FULL, icons::PERSON_ADD)
            }
            BandKind::Ended => {
                add(act("band-ok", t("common.ok"), Look::Second).click(move |_, _, _| sync.dismiss_ended()));
                os(icons::PERSON_OFF, icons::BAD)
            }
            BandKind::Linked => {
                add(act("band-ok", t("common.ok"), Look::Second).click(move |_, _, _| sync.dismiss_linked_note()));
                os(icons::CHECK_FULL, icons::CHECK)
            }
            BandKind::Missing { path } => {
                add(act("band-stop", t("env.share.file.stopHere"), Look::Second).click(move |_, _, _| sync.stop_syncing_here(&folder, &path)));
                os(icons::DOC_DOTS, icons::DOC)
            }
            BandKind::Error => icons::BAD,
            BandKind::HardLinked => icons::CHAIN,
            BandKind::ChangedOnDisk => {
                add(act("band-load", t("env.loadDisk"), Look::Second).click(move |_, _, _| model.reload(true)));
                add(act("band-keep", t("env.keepMine"), Look::Primary).click(cx.listener(|this, _, _, cx| this.save(true, cx))));
                os(icons::WARN_FULL, icons::WARN)
            }
            BandKind::Held { people } => {
                if !people.is_empty() {
                    words.push(kit::faces(&people, 1.25, 2, ground(), cx).into_any_element());
                }
                add(btn(("band-save", i), t("env.band.held.save"), Look::Second, os(Size::Sm, Size::Xs)).key(os("\u{2318}S", "Ctrl+S")).click(cx.listener(|this, _, _, cx| this.save(false, cx))));
                icons::CLOCK
            }
            BandKind::FileLocked | BandKind::OnlyMe { .. } => os(icons::LOCK_FULL, icons::LOCK),
            BandKind::LoneCr => os(icons::WARN_FULL, icons::WARN),
            BandKind::Danger { name } => {
                words.push(kit::var(&name).into_any_element());
                let (apply, n) = (model.clone(), name.clone());
                add(act("band-skip", t("env.share.danger.skip"), Look::Second).click(move |_, _, _| model.skip_danger(&name)));
                add(act("band-apply", t("env.share.danger.apply"), Look::Primary).click(move |_, _, _| apply.resolve(&n, true)));
                os(icons::WARN_FULL, icons::DANGER)
            }
            BandKind::Unwritable { name } => {
                words.push(kit::var(&name).into_any_element());
                add(act("band-skip", t("env.share.danger.skip"), Look::Primary).click(move |_, _, _| model.skip_danger(&name)));
                os(icons::WARN_FULL, icons::DANGER)
            }
            BandKind::Conflict { name, .. } => {
                words.push(kit::var(&name).into_any_element());
                let (mine, n) = (model.clone(), name.clone());
                let pair = kit::pair(i, (t("env.share.conflict.theirs"), move |_: &mut Window, _: &mut App| model.resolve(&name, true)), (t("env.share.conflict.mine"), move |_: &mut Window, _: &mut App| mine.resolve(&n, false)));
                actions.push(pair.into_any_element());
                os(icons::WARN_FULL, icons::WARN)
            }
        };
        let text = b.text.render();
        // What a screen reader hears before the answers: whose name it is about, and what happened to it.
        let mut heard = match &b.kind {
            BandKind::Danger { name } | BandKind::Unwritable { name } | BandKind::Conflict { name, .. } => format!("{name}: {text}"),
            _ => text.clone(),
        };
        words.push(say(text));
        if let BandKind::Conflict { tail: Some(tail), .. } = &b.kind {
            // Only the last four characters of their value, as the server sends it: never the whole of it.
            let theirs = tp("env.band.theirs.peek", &[("tail", tail)]);
            heard = format!("{heard} {theirs}");
            words.push(
                div()
                    .id(("band-peek", i))
                    .flex_none()
                    .px(r(0.5))
                    .py(r(0.125))
                    .rounded(r(0.375))
                    .when(!hand::own(), |d| d.bg(ca("deep", 0.5)))
                    .font_family(mono())
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(r(0.75))
                    .text_color(c("txt3"))
                    .tooltip(tip(t("env.band.theirs.peek.help")))
                    .child(if hand::own() { div().flex().child("[ ").child(theirs).child(" ]") } else { crate::track::tight(theirs, 0.1) })
                    .into_any_element(),
            );
        }
        let band = kit::band(b.tone, svg, words, actions).id(("env-band", i)).role(Role::Group).aria_label(heard);
        if cfg!(windows) { kit::risen(("env-band-in", i), kit::Move::Glide(0.22), 0.0, band).into_any_element() } else { band.into_any_element() }
    }

    /// What was deleted in the last 14 days, with Restore.
    pub(super) fn deleted(&self, cx: &mut Context<Self>) -> Option<Div> {
        let st = &self.st;
        if st.deleted.is_empty() || st.phase != Phase::Editor {
            return None;
        }
        let line = || div().flex().items_center().gap(u(8.0)).when(cfg!(windows), |d| d.min_h(r(1.75)));
        let rows = st.deleted.iter().enumerate().filter(|_| st.show_deleted).map(|(i, d)| {
            let (name, version) = (d.name.clone(), d.version);
            let when = d.at.map(|at| format!(" \u{b7} {}", kit::ago(at))).unwrap_or_default();
            line()
                .child(div().font_weight(os(FontWeight::SEMIBOLD, FontWeight::BOLD)).text_color(c("txt")).child(d.name.clone()))
                .child(one_line(format!("{}{when}", d.by)).flex_1().text_color(quiet(os("dim2", "dim"))))
                .child(small(("env-restore", i).into(), t("env.share.deleted.restore"), Look::Second, cx.listener(move |this, _, _, _| this.model.restore(&name, version))))
        });
        let rows: Vec<_> = rows.collect();
        let more = t(if st.show_deleted { "common.close" } else { "env.share.deleted.show" });
        let head = line()
            .child(div().text_color(quiet("dim")).child(kit::count("env.share.deleted.summary", st.deleted.len())))
            .child(small("env-deleted".into(), more, Look::Ghost, cx.listener(|this, _, _, _| this.model.toggle_deleted())));
        let list = div().flex().flex_none().flex_col().child(head).children(rows);
        // The Mac's closed list is one line in the middle.
        Some(if cfg!(windows) { list.mt(r(0.125)).pt(r(0.25)).px(r(0.5)).text_size(r(0.75)) } else { list.when(!st.show_deleted, |d| d.items_center()).gap(u(4.0)).px(u(14.0)).pb(u(10.0)) })
    }
}

/// The list's own small button: the Mac's is a grey plate, Windows' the kit's smallest (`look`).
fn small(id: ElementId, label: String, look: Look, click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> AnyElement {
    if cfg!(windows) || hand::own() {
        return btn(id, label, look, Size::Xs).click(click).into_any_element();
    }
    let plate = |alpha: f32| white().opacity(alpha);
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .flex()
        .flex_none()
        .items_center()
        .h(u(22.0))
        .px(u(8.0))
        .rounded(u(4.0))
        .bg(plate(0.07))
        .cursor(shape::pointer())
        .tab_index(0)
        .focus_visible(|s| s.border_1().border_color(c("hi")))
        .active(move |s| s.bg(plate(0.16)))
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(click)
        .child(label)
        .into_any_element()
}

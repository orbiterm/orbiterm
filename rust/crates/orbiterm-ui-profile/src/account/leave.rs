//! The sheets that end or move an account: sign out, delete my data, merge.
use super::*;

pub(super) struct SignOut {
    pub(super) name: String,
    pub(super) many: bool,
    /// Cancel has the keyboard: a stray Enter doesn't sign out.
    pub(super) focus: FocusHandle,
}

/// "Sign out on this computer?", then the sign-out: this computer goes on as a guest.
pub fn sign_out(window: &mut Window, cx: &mut App) {
    with_account(window, cx, |a, window, cx| {
        if a.signed_in {
            let view = cx.new(|cx| SignOut { name: a.name.clone().unwrap_or_default(), many: a.devices.len() > 1, focus: cx.focus_handle() });
            layer::sheet_veiled(view, askbox::VEIL, window, cx);
        }
    });
}

impl Focusable for SignOut {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for SignOut {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let text = format!("{} {}", t(if self.many { "account.signOut.bodyMany" } else { "account.signOut.body" }), tp("account.signOut.guest", &[("name", &self.name)]));
        askbox::over(t("account.signOut.title"), 480.0, window)
            .child(askbox::text(text))
            .child(
                askbox::buttons()
                    .child(askbox::button("no", t("common.cancel"), Tone::Plain).track_focus(&self.focus).on_click(|_, window, cx| layer::close_sheet(window, cx)))
                    .child(askbox::button("yes", t("account.signOut.btn"), Tone::Go).on_click(|_, window, cx| {
                        layer::close_sheet(window, cx);
                        do_sign_out(cx);
                    })),
            )
    }
}

pub(super) fn do_sign_out(cx: &mut App) {
    let Some(online) = Online::global(cx) else { return layer::toast_error(err_text("offline"), cx) };
    let cloud = online.read(cx).cloud.clone();
    cx.spawn(async move |cx| {
        let run = cloud.clone();
        let got = cx.background_spawn(async move { run.sign_out() }).await;
        cx.update(|cx| match got {
            Ok(()) => {
                let s = cloud.state();
                let name = s.hacker_name.as_ref().map_or_else(|| t("account.guest"), |n| format!("{n}{}", xp::tag_text(s.tag)));
                mine(cx).update(cx, |m, cx| m.renew(cx));
                layer::toast(tp("account.toast.signedOut", &[("name", &name)]), cx);
            }
            Err(e) => layer::toast_error(err_text(&e.code), cx),
        });
    })
    .detach();
}

pub(super) struct Leave {
    pub(super) a: AccountInfo,
    pub(super) days: i64,
    /// (id, words); the server's when they come before one was picked.
    pub(super) reasons: Vec<(String, String)>,
    pub(super) picked: Option<String>,
    pub(super) words: Entity<TextareaState>,
    pub(super) busy: bool,
    pub(super) focus: FocusHandle,
}

/// "Delete your account?": what happens, why you leave (optional), and the button that does it.
pub fn delete_data(window: &mut Window, cx: &mut App) {
    with_account(window, cx, |a, window, cx| {
        let view = cx.new(|cx| Leave::new(a, window, cx));
        layer::sheet_veiled(view, askbox::VEIL, window, cx);
    });
}

impl Focusable for Leave {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Leave {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (a, all, days) = (&self.a, self.a.signed_in, self.days.to_string());
        // Sentences in the sans and a little larger: the monospace reads slowly.
        let size = askbox::size(window) + 1.5;
        let n = a.devices.len();
        let back = [a.github.as_ref().map(|g| tp("account.leave.viaGithub", &[("name", g)])), a.email.as_ref().map(|e| tp("account.leave.viaEmail", &[("email", e)]))].into_iter().flatten().collect::<Vec<_>>().join(&t("account.leave.or"));
        let after = |text: &str| Self::fact(tp("account.leave.afterHead", &[("days", &days)]), t(text), true);
        let facts = if all {
            let place = tp(if n > 2 { "account.leave.where.many" } else if n == 2 { "account.leave.where.two" } else { "account.leave.where.one" }, &[("n", &n.to_string())]);
            vec![
                Self::fact(t("account.leave.now"), tp("account.leave.nowAll", &[("where", &place)]), false),
                Self::fact(t("account.leave.changed"), tp("account.leave.changedBody", &[("back", &back), ("days", &days)]), false),
                after("account.leave.afterAll"),
            ]
        } else {
            vec![Self::fact(t("account.leave.now"), t("account.leave.nowGuest"), false), after("account.leave.afterGuest")]
        };
        let options = self.reasons.clone().into_iter().chain([("other".to_owned(), t("account.reason.other"))]).enumerate().map(|(i, (id, label))| self.reason(i, id, label, cx)).collect::<Vec<_>>();
        let words = (self.picked.as_deref() == Some("other")).then(|| {
            let typing = self.words.focus_handle(cx).is_focused(window);
            let field = div().h(u(size * 4.5 + 18.0)).px(u(10.0)).py(u(8.0)).rounded(u(6.0)).border_1().bg(hand::well(0.35)).text_color(c("hi"));
            let field = if hand::own() { field.border_color(if typing { hand::on() } else { line() }).as_field() } else if typing { field.border_color(c("accent")).shadow(vec![BoxShadow { spread_radius: px(3.0), ..light(ca("accent", 0.22), 0.0) }]) } else { field.border_color(ca("accent", 0.45)) };
            div()
                .flex()
                .flex_col()
                .gap(u(5.0))
                .mt(u(4.0))
                .ml(u(34.0))
                .child(div().text_color(c("txt2")).text_size(u(size * 0.92)).child(t("account.leave.words")))
                .child(field.child(Textarea::new(&self.words)))
        });
        let legend = div()
            .flex()
            .items_center()
            .gap(u(6.0 + size * 0.28))
            .px(u(6.0))
            .child(div().text_color(hand::heading(c("hi"))).font_weight(FontWeight::BOLD).child(t("account.leave.why")))
            .child(
                div()
                    .text_size(u(size * 0.82))
                    .map(|d| if hand::own() { d.text_color(c("txt3")) } else { d.px(u(8.0)).py(u(1.0)).rounded_full().bg(ca("accent", 0.15)).text_color(c("accent-soft")).font_weight(FontWeight::SEMIBOLD) })
                    .child(t("account.leave.optional")),
            );
        let why = framed(legend)
            .child(div().id("reasons").role(Role::RadioGroup).aria_label(t("account.leave.why")).children(options))
            .children(words)
            .child(div().mt(u(8.0)).mx(u(8.0)).mb(u(2.0)).text_color(c("txt3")).text_size(u(size * 0.9)).child(t(if all { "account.leave.noteAccount" } else { "account.leave.noteData" })));
        let answer = |id, label: &str, tone| askbox::button(id, t(label), tone).h(u(30.0)).px(u(14.0));
        let mut go = answer("go", if all { "account.leave.btnAccount" } else { "account.leave.btnData" }, Tone::Leave);
        go = if self.busy { controls::off(go) } else { go.on_click(cx.listener(|this, _, window, cx| this.go(window, cx))) };
        let buttons = askbox::buttons().child(answer("no", "common.cancel", Tone::Plain).track_focus(&self.focus).on_click(|_, window, cx| layer::close_sheet(window, cx))).child(go);
        askbox::shell(500.0, ca("red", 0.6), ca("red", 0.18), size)
            .when(hand::own(), |d| d.border_color(ca("red", 0.75)))
            .id("leave")
            .max_h(window.viewport_size().height - px(48.0))
            .overflow_y_scroll()
            .font_family(sans())
            .line_height(relative(1.5))
            .on_action(|_: &Escape, window, cx| layer::close_sheet(window, cx))
            .child(div().text_color(hand::heading(c("hi"))).font_weight(FontWeight::BOLD).text_size(u(size * 1.3)).child(t(if all { "account.leave.titleAccount" } else { "account.leave.titleData" })))
            .child(div().flex().flex_col().gap(u(hand::either(8.0, 0.0))).mt(u(12.0)).mb(u(16.0)).children(facts))
            .child(why)
            .child(div().mt(u(12.0)).mb(u(14.0)).text_color(c("txt3")).child(t("account.leave.keep")))
            .child(buttons)
    }
}

pub(super) struct Merge {
    pub(super) p: Pending,
    /// This computer's name stays; None until one is picked.
    pub(super) keep: Option<bool>,
    pub(super) busy: bool,
    pub(super) focus: FocusHandle,
}

/// The question a sign-in that met another account asks: whose name and settings stay.
pub(super) fn merge_sheet(p: Pending, window: &mut Window, cx: &mut App) {
    let keep = b(&p.theirs, "deleted").then_some(false);
    let view = cx.new(|cx| Merge { keep, p, busy: false, focus: cx.focus_handle() });
    // Bare: Esc and a click beside it decide nothing. Only signing in again would bring the question back.
    layer::sheet_bare(view, window, cx);
}

impl Focusable for Merge {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Merge {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let back = b(&self.p.theirs, "deleted");
        let via = if self.p.kind == "github" { "github" } else { "email" };
        let until = opt(&self.p.theirs, "keptUntil").map(|at| common::long_date(&at, false)).filter(|d| !d.is_empty());
        let size = askbox::size(window);
        let here = self.side(true, t("account.dev.this"), size, cx);
        let (title, text, sides, facts, go) = if back {
            (
                "account.merge.back.title",
                match &until {
                    Some(until) => tp(&format!("account.merge.back.body.{via}.until"), &[("until", until)]),
                    None => t(&format!("account.merge.back.body.{via}")),
                },
                [self.side(false, t("account.merge.deleted"), size, cx), here],
                ["account.merge.back.f1", "account.merge.f.hours", "account.merge.f.freed"],
                "account.merge.back.btn",
            )
        } else {
            ("account.merge.join.title", t(&format!("account.merge.join.body.{via}")), [here, self.side(false, t("account.merge.other"), size, cx)], ["account.merge.f.hours", "account.merge.join.f1", "account.merge.f.freed"], "account.merge.btn")
        };
        let go = askbox::button("merge", t(if self.busy { "account.merge.merging" } else { go }), Tone::Go);
        let go = if self.keep.is_none() || self.busy { controls::off(go) } else { go.on_click(cx.listener(|this, _, window, cx| this.answer(true, window, cx))) };
        let frame = askbox::over(t(title), 480.0, window)
            .track_focus(&self.focus)
            .child(askbox::text(text))
            .child(div().id("sides").role(Role::RadioGroup).aria_label(t(title)).flex().gap(u(10.0)).mb(u(10.0)).children(sides))
            .child(div().flex().flex_col().mb(u(14.0)).text_color(c("txt2")).line_height(relative(1.6)).children(facts.map(|f| div().relative().pl(u(18.0)).child(point_of_list()).child(t(f)))))
            .child(askbox::buttons().child(askbox::button("notnow", t("account.notNow"), Tone::Plain).on_click(cx.listener(|this, _, window, cx| this.answer(false, window, cx)))).child(go));
        askbox::veiled(frame)
    }
}

impl Leave {
    pub(super) fn new(a: AccountInfo, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let words = cx.new(|cx| TextareaState::new(window, cx));
        let task = online::ask(cx, account::leave_reasons);
        cx.spawn(async move |this, cx| {
            if let Ok(v) = task.await {
                let _ = this.update(cx, |this, cx| {
                    this.days = Some(int(&v, "days")).filter(|d| *d > 0).unwrap_or(this.days);
                    let theirs: Vec<(String, String)> = common::list(&v, "reasons").iter().map(|r| (s(r, "id"), s(r, "label"))).filter(|(id, _)| !id.is_empty()).collect();
                    if this.picked.is_none() && !theirs.is_empty() {
                        this.reasons = theirs;
                    }
                    cx.notify();
                });
            }
        })
        .detach();
        let reasons = ["not_using", "broken", "missing", "privacy", "other_account"].map(|id| (id.to_owned(), t(&format!("account.reason.{id}")))).into();
        Leave { a, days: 30, reasons, picked: None, words, busy: false, focus: cx.focus_handle() }
    }

    pub(super) fn pick(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        // The question is optional: a second click takes the answer back.
        self.picked = (self.picked.as_deref() != Some(id)).then(|| id.to_owned());
        if self.picked.as_deref() == Some("other") {
            self.words.update(cx, |w, cx| w.focus(window, cx));
        }
        cx.notify();
    }

    pub(super) fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(online) = Online::global(cx).filter(|_| !self.busy) else { return };
        self.busy = true;
        cx.notify();
        let reason = self.picked.clone().unwrap_or_default();
        let text = if reason == "other" { self.words.read(cx).value().trim().chars().take(1000).collect() } else { String::new() };
        let (all, days) = (self.a.signed_in, self.days);
        let cloud = online.read(cx).cloud.clone();
        cx.spawn_in(window, async move |this, cx| {
            let got = cx.background_spawn(async move { cloud.delete_account(&reason, &text) }).await;
            let gone = got.is_ok();
            let _ = cx.update(|_, cx| match got {
                Ok(()) => {
                    mine(cx).update(cx, |m, cx| m.forget(cx));
                    layer::toast(if all { tp("account.toast.accountDeleted", &[("days", &days.to_string())]) } else { t("account.toast.dataDeleted") }, cx);
                }
                Err(e) => layer::toast_error(err_text(&e.code), cx),
            });
            // Not when it was closed meanwhile.
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                cx.notify();
                if gone {
                    layer::close_view(cx.entity_id(), window, cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn fact(head: String, text: String, end: bool) -> Div {
        if hand::own() {
            let (sign, tone, words) = if end { ("! ", c("red-soft"), c("red-soft")) } else { ("- ", c("txt3"), c("sky")) };
            let head = div().flex().text_color(words).font_weight(FontWeight::BOLD).child(div().flex_none().text_color(tone).child(sign)).child(head);
            let line = (!end).then(|| hand::dashes().absolute().left_0().bottom_0());
            return div().relative().pt(u(7.0)).pb(u(8.0)).children(line).child(head).child(div().pl(u(15.0)).text_color(c("txt")).child(text));
        }
        let (edge, words) = if end { ("red", "red-soft") } else { ("accent", "accent-soft") };
        div()
            .pt(u(8.0))
            .pb(u(9.0))
            .pl(u(13.0))
            .pr(u(12.0))
            .border_l_3()
            .border_color(ca(edge, if end { 1.0 } else { 0.75 }))
            .rounded_r(u(6.0))
            .bg(ca(edge, if end { 0.09 } else { 0.08 }))
            .child(div().text_color(c(words)).font_weight(FontWeight::BOLD).child(head))
            .child(div().text_color(c("txt")).child(text))
    }

    pub(super) fn reason(&self, i: usize, id: String, label: String, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.picked.as_deref() == Some(id.as_str());
        let dot = if hand::own() { hand::one_of(on) } else { div().size(u(16.0)).flex_none().flex().items_center().justify_center().rounded_full().border(px(1.5)).border_color(if on { c("accent") } else { ca("accent", 0.6) }).when(on, |d| d.child(div().size(u(8.0)).rounded_full().bg(c("accent")))) };
        div()
            .id(("reason", i))
            .flex()
            .items_center()
            .gap(u(10.0))
            .min_h(u(32.0))
            .px(u(8.0))
            .py(u(4.0))
            .rounded(u(6.0))
            .border_1()
            .cursor(pointer())
            .role(Role::RadioButton)
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .aria_label(label.clone())
            .tab_index(0)
            .map(|d| match (on, hand::own()) {
                (true, true) => d.border_color(transparent_black()).as_picked().text_color(hand::on()),
                (true, _) => d.border_color(ca("accent", 0.75)).bg(ca("accent", 0.14)).text_color(c("hi")),
                _ => d.border_color(transparent_black()).hover(|s| s.bg(hand::touch(0.09))),
            })
            .focus_visible(|s| s.border_color(c("accent-soft")))
            .child(dot)
            .child(div().flex_1().min_w_0().child(label))
            .on_click(cx.listener(move |this, _, window, cx| this.pick(&id, window, cx)))
    }
}

/// What stands before a line of a list.
fn point_of_list() -> Div {
    let at = div().absolute();
    if hand::own() { at.left_0().top_0().text_color(c("txt3")).child("-") } else { at.left(u(5.0)).top(u(7.0)).size(u(3.5)).rounded_full().bg(c("txt2")) }
}

/// A box with its title in its upper line (`<fieldset>` with its `<legend>`), which stops for it.
fn framed(legend: Div) -> Div {
    let title = Rc::new(Cell::new(Bounds::<Pixels>::default()));
    let found = title.clone();
    let (edge, ground) = if hand::own() { (hair(), transparent_black()) } else { (ca("accent", 0.25), black().opacity(0.22)) };
    let line = canvas(
        |_, _, _| (),
        move |all, _, window, _| {
            let (title, thin) = (title.get(), px(1.0));
            let frame = Bounds::from_corners(point(all.left(), title.center().y - thin / 2.0), all.bottom_right());
            let pieces = [
                Bounds::from_corners(frame.origin, point(title.left(), frame.bottom())),
                Bounds::from_corners(point(title.left(), frame.top() + thin), point(title.right(), frame.bottom())),
                Bounds::from_corners(point(title.right(), frame.top()), frame.bottom_right()),
            ];
            for bounds in pieces {
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    window.paint_quad(quad(frame, ui::scope::cpx(8.0), ground, thin, edge, BorderStyle::Solid));
                });
            }
        },
    );
    div()
        .relative()
        .px(u(11.0))
        .pb(u(9.0))
        .child(line.absolute().inset_0())
        .child(div().flex().mb(u(10.0)).on_children_prepainted(move |all, _, _| found.set(all.first().copied().unwrap_or_default())).child(legend))
}

impl Merge {
    pub(super) fn side(&self, mine: bool, label: String, size: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let who = if mine { &self.p.mine } else { &self.p.theirs };
        let on = self.keep == Some(mine);
        let count = |key: &str, field: &str| tp(key, &[("count", &int(who, field).to_string())]);
        let hours = tp("account.merge.hours", &[("hours", &orbiterm_base::i18n::grouped(common::n(who, "hours").round() as i64))]);
        div()
            .id(if mine { "keep-mine" } else { "keep-theirs" })
            .flex()
            .flex_col()
            .gap(u(3.0))
            .flex_1()
            .min_w_0()
            .px(u(14.0))
            .py(u(12.0))
            .rounded(u(8.0))
            .border_1()
            .cursor(pointer())
            .role(Role::RadioButton)
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .aria_label(format!("{label}: {}", s(who, "name")))
            .tab_index(0)
            .map(|d| match (on, hand::own()) {
                (true, true) => d.border_color(hand::on()).bg(hand::pick(0.0)),
                (false, true) => d.border_color(hair()).hover(|s| s.border_color(hand::on()).bg(hand::touch(0.0))),
                (true, _) => d.border_color(c("accent")).bg(ca("accent", 0.14)).shadow(vec![common::inner(2.0, 0.0, c("accent"))]),
                _ => d.border_color(ca("accent", 0.25)).bg(black().opacity(0.25)).hover(|s| s.border_color(ca("accent", 0.6))),
            })
            .focus_visible(|s| s.border_color(c("accent-pale")))
            .child(
                div()
                    .flex()
                    .gap(u(6.0))
                    .text_size(u(size * 0.8))
                    .text_color(if !hand::own() { c("dim") } else if on { hand::on() } else { c("txt3") })
                    .children(hand::own().then(|| hand::one_of(on)))
                    .child(ui::shape::spaced(&common::upper(&label), 0.08)),
            )
            .child(div().flex().items_baseline().min_w_0().text_size(u(size * 1.15)).child(one_line(s(who, "name")).text_color(c("hi")).font_weight(FontWeight::BOLD)).child(div().flex_none().text_color(c("accent-soft")).child(common::tag(int(who, "tag")))))
            .child(div().text_color(c(hand::either("accent-soft", "violet"))).child(format!("{} · {}", tp("account.merge.level", &[("level", &int(who, "level").to_string())]), s(who, "rank"))))
            .child(div().text_color(c("dim")).child(format!("{hours} · {} · {}", count("account.merge.friends", "friends"), count("account.merge.computers", "devices"))))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.keep = Some(mine);
                cx.notify();
            }))
    }

    /// "merge" with what is picked, or "not now", which drops the question.
    pub(super) fn answer(&mut self, merge: bool, window: &mut Window, cx: &mut Context<Self>) {
        let keep = self.keep;
        if self.busy || merge && keep.is_none() {
            return;
        }
        self.busy = merge;
        cx.notify();
        let (id, back, me) = (self.p.id.clone(), b(&self.p.theirs, "deleted"), cx.entity_id());
        let task = online::ask(cx, move |c| if merge { account::merge(c, &id, keep == Some(true)) } else { account::merge_cancel(c, &id) });
        if !merge {
            layer::close_sheet(window, cx);
        }
        window
            .spawn(cx, async move |cx| {
                let got = task.await;
                let _ = cx.update(|window, cx| {
                    if merge {
                        layer::close_view(me, window, cx);
                    }
                    match got {
                        Ok(info) => {
                            let name = handle(&info);
                            mine(cx).update(cx, |m, cx| m.set_account(info, cx));
                            if merge {
                                layer::toast(tp(if back { "account.toast.back" } else { "account.toast.merged" }, &[("name", &name)]), cx);
                                refresh_cloud(cx);
                                if let Some(m) = Messages::global(cx) {
                                    m.update(cx, |m, cx| m.load(cx));
                                }
                            }
                        }
                        Err(e) if merge => layer::toast_error(err_text(&e.code), cx),
                        Err(_) => {}
                    }
                });
            })
            .detach();
    }
}

//! What each step of the welcome shows: its body and its foot.

use super::*;

impl Welcome {
    pub(super) fn body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> (Div, Div) {
        match self.step {
            Step::Pick => self.pick(cx),
            Step::Name | Step::NewName => self.pick_name(window, cx),
            Step::Email => self.ask_email(window, cx),
            Step::Code => self.ask_code(window, cx),
            Step::Github => self.in_browser(cx),
        }
    }

    /// The three ways in.
    fn pick(&mut self, cx: &mut Context<Self>) -> (Div, Div) {
        // `filter: drop-shadow(0 0 6px …)`: in WebKit its px are the deviation, a text-shadow's twice that.
        let sign = |text: &'static str| {
            let sign = div().font_weight(FontWeight::BOLD).text_size(cpx(hand::either(17.0, 15.0)));
            if hand::own() { sign.child(text) } else { sign.child(glow(text, 12.0, ca("accent", 0.6))) }.into_any_element()
        };
        let accent = u32::from(Rgba::from(c("accent"))) >> 8;
        // (Its sizes are those of the app's own text, the dialog's is smaller.)
        let px = ui::TEXT / 12.0;
        let mark = if hand::own() { ui::picture(GH).size(cpx(16.0)).text_color(c("warn")).into_any_element() } else { ui::pictures::shining(GH, (18.0 * px, 18.0 * px), accent, 6.0 * px, accent, 0.6, cx).into_any_element() };
        let a = self.way("w-github", mark, t("cloud.welcome.github"), t("cloud.welcome.githubSub"), cx, |t, w, c| t.github(w, c));
        let e = self.way("w-email", sign("@"), t("cloud.welcome.email"), t("cloud.welcome.emailSub"), cx, |t, w, c| t.go(Step::Email, w, c));
        let n = self.way("w-name", sign("$"), t("cloud.welcome.name"), tp("cloud.welcome.nameSub", &[("machine", machine())]), cx, |t, w, c| t.go(Step::Name, w, c));
        let terms = self.linked(
            "w-terms",
            "cloud.terms.line",
            vec![
                ("terms", t("cloud.terms.terms"), Box::new(|_, cx| open_url(&format!("{LEGAL}/terms/"), cx))),
                ("privacy", t("cloud.terms.privacy"), Box::new(|_, cx| open_url(&format!("{LEGAL}/privacy/"), cx))),
            ],
        );
        (
            pk_body()
                .child(typed("w-link", format!("> {}", t("cloud.welcome.link")), c(hand::either("dim", "txt3")), 250.0))
                .child(typed("w-identify", format!("> {}", t("cloud.welcome.identify")), c(hand::either("accent-soft", "accent")), 950.0))
                .child(div().relative().flex().flex_col().gap(cpx(if hand::characters() { 0.0 } else { hand::either(8.0, 6.0) })).mt(cpx(11.0)).mb(cpx(6.0)).children(hand::over_row()).child(a).child(e).child(n))
                .child(self.say_line(cx))
                .child(self.hint(t("cloud.welcome.haveAccount"), false))
                .child(div().mt(cpx(10.0)).text_color(c("dim")).text_size(em(0.9)).child(terms)),
            pk_foot().child(pk_note(t("cloud.welcome.footPick"))),
        )
    }

    /// The hacker name: a guest's, or a new account's.
    fn pick_name(&mut self, window: &mut Window, cx: &mut Context<Self>) -> (Div, Div) {
        let input = self.name.clone();
        let count = input.as_ref().map(|i| i.read(cx).value().chars().count());
        let ready = self.name_ready(cx);
        let new = self.step == Step::NewName;
        let a = self.account.clone();
        let mut body = pk_body();
        if new {
            let github = a.as_ref().and_then(|a| a.github.clone());
            let mark = if github.is_some() { orbiterm_ui::picture(GH).size(cpx(13.0)).mr(cpx(3.0)).text_color(c("txt2")).into_any_element() } else { div().mr(em(0.6)).child("@").into_any_element() };
            let who = github.or_else(|| a.as_ref().and_then(|a| a.email.clone())).unwrap_or_default();
            // `.acct-ok`
            let signed = div().flex_none().h(cpx(16.0)).line_height(cpx(16.0)).mr(em(0.602)).px(cpx(8.0)).rounded(cpx(9.0)).bg(ca("green", 0.14)).text_color(c("green")).font_weight(FontWeight::BOLD).when(hand::own(), |d| d.px_0().bg(transparent_black())).child(t("cloud.welcome.signedIn"));
            body = body
                .child(heading(&t("cloud.welcome.newHead")))
                .child(div().mb(cpx(8.0)).flex().items_center().text_color(c("txt2")).line_height(relative(1.5)).child(signed).child(mark).child(ui::one_line(who).text_color(c("hi")).font_weight(FontWeight::BOLD)))
                .child(div().mb(cpx(8.0)).text_color(c("txt2")).line_height(relative(1.5)).child(t("cloud.welcome.lastStep")));
        } else {
            body = body.child(heading(&t("cloud.welcome.nameHead")));
        }
        if let Some(i) = &input {
            let field = self.field("$", i, count, window, cx);
            // It shakes once for every refusal (hk-shake: 5 px each way, 0.32 s).
            body = body.child(if self.shakes > 0 && !cx.reduce_motion() {
                field.relative().with_animation(("hk-shake", self.shakes), Animation::new(Duration::from_millis(320)), |d, k| d.left(px(shake_at(k)))).into_any_element()
            } else {
                field.into_any_element()
            });
        }
        body = body
            .child(self.say_line(cx))
            .child(self.hint(tp("cloud.name.hint1", &[("max", &MAX.to_string())]), self.flash).transition(orbiterm_ui::motion::ms(200)))
            .child(self.hint(t("cloud.name.hint2"), false));
        if new && let Some(hint) = a.as_ref().and_then(|a| a.email_hint.clone()) {
            body = body.child(self.other_account(&hint, cx));
        }
        let enter = if ready {
            pk_button("w-enter", t("cloud.welcome.enter"), true).on_click(cx.listener(|this, _, window, cx| this.submit_name(window, cx)))
        } else {
            pk_off("w-enter", t("cloud.welcome.enter"))
        };
        let note = if new { t("cloud.welcome.footNew") } else { tp("cloud.welcome.footName", &[("machine", machine())]) };
        (body, pk_foot().child(self.back_button(cx)).child(pk_note(note)).child(enter))
    }

    /// The person has an account under another address, it seems: a button that goes there.
    fn other_account(&self, hint: &str, cx: &mut Context<Self>) -> Div {
        let text = marked(&tp("cloud.welcome.hintOther", &[("email", hint)]), bold(c("hi")));
        // `.mn-btn.go`
        let go = pk_button("w-hint", t("cloud.welcome.hintGo"), false).h(cpx(26.0)).px(cpx(7.0)).rounded(cpx(4.0)).border_color(ca("green", 0.6)).text_color(c("green")).on_click(cx.listener(|this, _, window, cx| {
            this.email = this.account.as_ref().and_then(|a| a.email_hint.clone()).unwrap_or_default();
            this.send_code(window, cx);
        }));
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(cpx(10.0))
            .mt(cpx(12.0))
            .px(cpx(10.0))
            .py(cpx(8.0))
            .map(|d| if hand::own() { d.relative().px_0().children(hand::parting()) } else { d.border_1().border_color(hand::rim(0.3)).rounded(cpx(6.0)).bg(hand::wash(0.06)) })
            .text_color(c("txt2"))
            .line_height(relative(1.45))
            .child(div().flex_1().min_w_0().child(text))
            .child(div().flex_none().child(go))
    }

    fn ask_email(&mut self, window: &mut Window, cx: &mut Context<Self>) -> (Div, Div) {
        let input = self.email_in.clone();
        let mut body = pk_body().child(heading(&t("cloud.welcome.emailHead")));
        if let Some(i) = &input {
            body = body.child(self.field("@", i, None, window, cx));
        }
        body = body.child(self.say_line(cx)).child(self.hint(t("cloud.welcome.emailHint"), false));
        let send = pk_button("w-send", t("cloud.welcome.sendCode"), true).on_click(cx.listener(|this, _, window, cx| this.send_code(window, cx)));
        (body, pk_foot().child(self.back_button(cx)).child(div().flex_1()).child(send))
    }

    fn ask_code(&mut self, window: &mut Window, cx: &mut Context<Self>) -> (Div, Div) {
        let (again, other) = (cx.weak_entity(), cx.weak_entity());
        let text = marked(&tp("cloud.welcome.codeSent", &[("email", &self.email)]), bold(c("hi")));
        let links = self.linked(
            "w-nocode",
            "cloud.welcome.noCode",
            vec![
                (
                    "again",
                    t("cloud.welcome.newCode"),
                    Box::new(move |window, cx| {
                        let _ = again.update(cx, |this, cx| this.send_code(window, cx));
                    }),
                ),
                (
                    "other",
                    t("cloud.welcome.otherAddress"),
                    Box::new(move |window, cx| {
                        let _ = other.update(cx, |this, cx| this.go(Step::Email, window, cx));
                    }),
                ),
            ],
        );
        let mut body = pk_body()
            .child(heading(&t("cloud.welcome.codeHead")))
            .child(div().mb(cpx(8.0)).text_color(c("txt2")).line_height(relative(1.5)).child(text));
        if let Some(i) = self.code_in.clone() {
            body = body.child(self.field("#", &i, None, window, cx));
        }
        body = body.child(self.say_line(cx)).child(div().mt(cpx(6.0)).text_color(c("dim")).text_size(em(0.9)).child(links));
        let verify = pk_button("w-verify", t("cloud.welcome.signIn"), true).on_click(cx.listener(|this, _, window, cx| this.verify(window, cx)));
        (body, pk_foot().child(self.back_button(cx)).child(div().flex_1()).child(verify))
    }

    /// GitHub is open in the browser.
    fn in_browser(&mut self, cx: &mut Context<Self>) -> (Div, Div) {
        let again = cx.weak_entity();
        let links = self.linked(
            "w-notab",
            "cloud.welcome.noTab",
            vec![(
                "again",
                t("cloud.welcome.openAgain"),
                Box::new(move |window, cx| {
                    let _ = again.update(cx, |this, cx| this.github(window, cx));
                }),
            )],
        );
        (
            pk_body()
                .child(heading(&t("cloud.welcome.githubHead")))
                .child(div().mb(cpx(8.0)).text_color(c("txt2")).line_height(relative(1.5)).child(t("cloud.welcome.githubWait")))
                .child(self.say_line(cx))
                .child(div().mt(cpx(6.0)).text_color(c("dim")).text_size(em(0.9)).child(links)),
            pk_foot().child(self.back_button(cx)).child(div().flex_1()),
        )
    }
}

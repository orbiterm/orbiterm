//! Signing in where a shared note needs an account: with GitHub in the browser, or a code by e-mail.

use crate::{c, ca, pt};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEvent, InputState};
use orbiterm_base::{t, tp};
use orbiterm_cloud::account;
use orbiterm_ui::online::ask;
use orbiterm_ui::shape;
use std::time::Instant;

pub struct SignedIn;

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Choose,
    Address,
    Code,
}

pub struct SignIn {
    /// Why it asks: the key of its first line (a shared note to open, or to share).
    why: &'static str,
    step: Step,
    email: String,
    input: Option<(Entity<InputState>, Subscription)>,
    /// What it says, and whether that is bad news.
    said: Option<(String, bool)>,
    busy: bool,
    /// Asks whether the browser is done, while the card is there.
    poll: Option<Task<()>>,
}

impl EventEmitter<SignedIn> for SignIn {}

fn error(code: &str, other: &str) -> String {
    let own = format!("notes.si.err.{code}");
    crate::known(&own).unwrap_or_else(|| t(other))
}

impl SignIn {
    pub fn new(why: &'static str) -> Self {
        SignIn { why, step: Step::Choose, email: String::new(), input: None, said: None, busy: false, poll: None }
    }

    fn say(&mut self, text: String, bad: bool, cx: &mut Context<Self>) {
        self.said = Some((text, bad));
        cx.notify();
    }

    fn go(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        self.poll = None;
        self.step = step;
        self.input = (step != Step::Choose).then(|| {
            let code = step == Step::Code;
            let email = self.email.clone();
            let input = cx.new(|cx| {
                let s = InputState::new(window, cx).placeholder(if code { t("notes.si.code") } else { "you@example.com".into() });
                if code { s } else { s.default_value(email) }
            });
            input.update(cx, |i, cx| i.focus(window, cx));
            let sub = cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    this.next(window, cx);
                }
            });
            (input, sub)
        });
        cx.notify();
    }

    fn github(&mut self, cx: &mut Context<Self>) {
        self.busy = true;
        self.say(t("notes.si.opening"), false, cx);
        let got = ask(cx, account::github_start);
        self.poll = Some(cx.spawn(async move |this, cx| {
            let got = got.await;
            let ok = this.update(cx, |s, cx| {
                s.busy = false;
                match got {
                    Ok(url) if url.starts_with("https://github.com/login/oauth/authorize?") => {
                        cx.open_url(&url);
                        s.say(t("notes.si.finish"), false, cx);
                        true
                    }
                    Ok(_) => {
                        s.say(t("notes.si.githubOff"), true, cx);
                        false
                    }
                    Err(e) => {
                        s.say(error(&e.code, "notes.si.githubOff"), true, cx);
                        false
                    }
                }
            });
            let from = Instant::now();
            while ok.as_ref().is_ok_and(|o| *o) && from.elapsed() < account::POLL_FOR {
                cx.background_executor().timer(account::POLL_EVERY).await;
                let Ok(asked) = this.update(cx, |_, cx| ask(cx, account::get)) else { return };
                if asked.await.is_ok_and(|a| a.signed_in) {
                    let _ = this.update(cx, |_, cx| cx.emit(SignedIn));
                    return;
                }
            }
        }));
    }

    /// The form's button: sends the code, or signs in with it.
    fn next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self.input.as_ref().map(|(i, _)| i.read(cx).value().trim().to_owned()).filter(|v| !v.is_empty() && !self.busy) else { return };
        if self.step == Step::Address {
            self.email = text.clone();
            self.busy = true;
            self.say(t("notes.si.sending"), false, cx);
            let sent = ask(cx, move |client| account::email_start(client, &text));
            cx.spawn_in(window, async move |this, cx| {
                let sent = sent.await;
                let _ = this.update_in(cx, |s, window, cx| {
                    s.busy = false;
                    match sent {
                        Ok(()) => {
                            s.go(Step::Code, window, cx);
                            s.say(tp("notes.si.sent", &[("email", &s.email)]), false, cx);
                        }
                        Err(e) => s.say(error(&e.code, "notes.si.sendFail"), true, cx),
                    }
                });
            })
            .detach();
            return;
        }
        let Some(code) = account::clean_code(&text) else { return };
        self.busy = true;
        self.say(t("notes.si.checking"), false, cx);
        let email = self.email.clone();
        let got = ask(cx, move |client| account::email_verify(client, &email, &code));
        cx.spawn(async move |this, cx| {
            let got = got.await;
            let _ = this.update(cx, |s, cx| {
                s.busy = false;
                match got {
                    // That address has an account of its own: joining the two is done in the settings, which show both and ask.
                    Ok((r, _)) if r == "merge" => s.say(t("notes.si.merge"), true, cx),
                    Ok(_) => cx.emit(SignedIn),
                    Err(e) => s.say(error(&e.code, "common.error.generic"), true, cx),
                }
            });
        })
        .detach();
    }
}

fn button(id: &'static str, label: String, main: bool, off: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(pt(7.0))
        .min_h(pt(36.0))
        .px(pt(6.0))
        .text_size(pt(12.0))
        // As main's page draws them: square, the main one in the system button's 2 px frame.
        .map(|d| if main { d.border_2().border_color(c("accent")).bg(ca("accent", 0.22)).text_color(c("hi")) } else { d.border_1().border_color(crate::line()).text_color(c("txt")) })
        .when(id == "si-github", |d| d.child(crate::panel::svg_icon(crate::glyph::GITHUB, 14.0, c("hi"))))
        .map(|d| if off { d.opacity(0.45) } else { d.cursor(shape::pointer()).hover(|s| s.border_color(c("accent")).text_color(c("hi"))) })
        .role(Role::Button)
        .aria_label(label.clone())
        .child(label)
}

impl Render for SignIn {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let off = self.busy;
        let body = match &self.input {
            None => div()
                .flex()
                .flex_wrap()
                .gap(pt(8.0))
                .child(button("si-github", t("notes.si.github"), true, off).when(!off, |d| d.on_click(cx.listener(|this, _, _, cx| this.github(cx)))))
                .child(button("si-email", t("notes.si.email"), false, false).on_click(cx.listener(|this, _, window, cx| {
                    this.said = None;
                    this.go(Step::Address, window, cx);
                }))),
            Some((input, _)) => {
                let code = self.step == Step::Code;
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(pt(8.0))
                    .child(div().id("si-field").role(Role::Group).aria_label(t(if code { "notes.si.code" } else { "notes.si.emailAria" })).flex_1().min_w(pt(180.0)).child(orbiterm_ui::field(Input::new(input))))
                    .child(button("si-next", t(if code { "notes.si.signIn" } else { "notes.si.sendCode" }), true, off).on_click(cx.listener(|this, _, window, cx| this.next(window, cx))))
                    .child(crate::share::link("si-back", t("common.back")).on_click(cx.listener(|this, _, window, cx| {
                        this.said = None;
                        this.go(Step::Choose, window, cx);
                    })))
            }
        };
        div()
            .flex()
            .flex_col()
            .gap(pt(10.0))
            .child(div().text_color(c("txt2")).child(t(self.why)))
            .child(body)
            .children(self.said.clone().map(|(text, bad)| div().id("si-said").role(if bad { Role::Alert } else { Role::Status }).text_size(pt(11.0)).text_color(c(if bad { "red" } else { "dim" })).child(text)))
    }
}

//! Signing in where a shared note needs an account: with GitHub in the browser, or a code by e-mail.

use crate::share::{PAGE_BUTTON, page_button};
use crate::{c, ca, line_px, pt};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEditorStyle, InputEvent, InputState};
use orbiterm_base::{t, tp};
use orbiterm_cloud::account;
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::online::ask;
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
    /// The key of what it says, and whether that is bad news.
    said: Option<(String, bool)>,
    busy: bool,
    /// Asks whether the browser is done, while the card is there.
    poll: Option<Task<()>>,
}

impl EventEmitter<SignedIn> for SignIn {}

fn error(code: &str, other: &str) -> String {
    let own = format!("notes.si.err.{code}");
    if crate::known(&own).is_some() { own } else { other.into() }
}

impl SignIn {
    pub fn new(why: &'static str) -> Self {
        SignIn { why, step: Step::Choose, email: String::new(), input: None, said: None, busy: false, poll: None }
    }

    fn say(&mut self, key: impl Into<String>, bad: bool, cx: &mut Context<Self>) {
        self.said = Some((key.into(), bad));
        cx.notify();
    }

    fn go(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        self.poll = None;
        self.step = step;
        self.input = (step != Step::Choose).then(|| {
            let code = step == Step::Code;
            let email = self.email.clone();
            let input = cx.new(|cx| {
                let s = InputState::new(window, cx).placeholder_from(move || if code { t("notes.si.code") } else { "you@example.com".into() });
                if code { s } else { s.default_value(email) }
            });
            input.update(cx, |i, cx| {
                i.set_editor_style(hand::typed(InputEditorStyle { foreground: c("txt"), muted_foreground: orbiterm_ui::plain_hint(), ..InputEditorStyle::default() }));
                i.focus(window, cx);
            });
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
        self.say("notes.si.opening", false, cx);
        let got = ask(cx, account::github_start);
        self.poll = Some(cx.spawn(async move |this, cx| {
            let got = got.await;
            let ok = this.update(cx, |s, cx| {
                s.busy = false;
                match got {
                    Ok(url) if url.starts_with("https://github.com/login/oauth/authorize?") => {
                        cx.open_url(&url);
                        s.say("notes.si.finish", false, cx);
                        true
                    }
                    Ok(_) => {
                        s.say("notes.si.githubOff", true, cx);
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
            self.say("notes.si.sending", false, cx);
            let sent = ask(cx, move |client| account::email_start(client, &text));
            cx.spawn_in(window, async move |this, cx| {
                let sent = sent.await;
                let _ = this.update_in(cx, |s, window, cx| {
                    s.busy = false;
                    match sent {
                        Ok(()) => {
                            s.go(Step::Code, window, cx);
                            s.say("notes.si.sent", false, cx);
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
        self.say("notes.si.checking", false, cx);
        let email = self.email.clone();
        let got = ask(cx, move |client| account::email_verify(client, &email, &code));
        cx.spawn(async move |this, cx| {
            let got = got.await;
            let _ = this.update(cx, |s, cx| {
                s.busy = false;
                match got {
                    // That address has an account of its own: joining the two is done in the settings, which show both and ask.
                    Ok((r, _)) if r == "merge" => s.say("notes.si.merge", true, cx),
                    Ok(_) => cx.emit(SignedIn),
                    Err(e) => s.say(error(&e.code, "common.error.generic"), true, cx),
                }
            });
        })
        .detach();
    }
}

fn main_button(id: &'static str, label: String, off: bool) -> Stateful<Div> {
    let (high, mark, ink) = if hand::own() { (28.0, 16.0, hand::main_ink()) } else { (36.0, 14.0, c("hi")) };
    page_button(id, label.clone(), off).justify_center().gap(pt(7.0)).min_h(pt(high)).when(id == "si-github", |d| d.child(crate::panel::svg_icon(crate::glyph::GITHUB, mark, ink))).child(label)
}

fn other_button(id: &'static str, label: String) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .min_h(pt(36.0))
        .px(pt(6.0))
        .text_size(pt(PAGE_BUTTON))
        .border_1()
        .border_color(crate::line())
        .text_color(c("txt"))
        .when(hand::own(), |d| d.min_h(pt(28.0)).px(pt(12.0)).text_size(pt(12.0)).font_weight(FontWeight::BOLD).border_color(transparent_black()).text_color(c("txt2")).as_key())
        .hover(|s| if hand::own() { s.as_key_over() } else { s.border_color(ca("accent", 0.6)).text_color(c("hi")) })
        .role(Role::Button)
        .aria_label(label.clone())
        .child(label)
}

impl Render for SignIn {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let off = self.busy;
        let body = match &self.input {
            None => div()
                .flex()
                .flex_wrap()
                .gap(pt(8.0))
                .child(main_button("si-github", t("notes.si.github"), off).when(!off, |d| d.on_click(cx.listener(|this, _, _, cx| this.github(cx)))))
                .child(other_button("si-email", t("notes.si.email")).on_click(cx.listener(|this, _, window, cx| {
                    this.said = None;
                    this.go(Step::Address, window, cx);
                }))),
            Some((input, _)) => {
                let code = self.step == Step::Code;
                let rim = if input.read(cx).focus_handle(cx).is_focused(window) { hand::either(ca("accent", 0.7), hand::on()) } else { crate::line() };
                let field = div().flex().items_center().h(pt(36.0)).px(pt(10.0)).border_1().border_color(rim).rounded(pt(8.0)).bg(hand::wash(0.05)).as_field().text_color(c("txt")).children(hand::prompt(false)).child(div().flex_1().min_w_0().child(Input::new(input)));
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(pt(8.0))
                    .child(div().id("si-field").role(Role::Group).aria_label(t(if code { "notes.si.code" } else { "notes.si.emailAria" })).flex_grow(1.0).flex_shrink(1.0).flex_basis(pt(180.0)).min_w_0().child(field))
                    .child(main_button("si-next", t(if code { "notes.si.signIn" } else { "notes.si.sendCode" }), off).on_click(cx.listener(|this, _, window, cx| this.next(window, cx))))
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
            .children(self.said.as_ref().map(|&(ref key, bad)| div().id("si-said").role(if bad { Role::Alert } else { Role::Status }).map(|d| if bad { d.my(pt(6.0)).text_size(pt(11.5)).line_height(line_px(11.5, 1.45)).text_color(c("red")) } else { d.text_size(pt(10.8)).line_height(line_px(10.8, 1.45)).text_color(c("dim")) }).child(tp(key, &[("email", &self.email)]))))
    }
}

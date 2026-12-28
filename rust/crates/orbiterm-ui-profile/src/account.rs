//! The account: signed out, signing in (GitHub in the browser, or a code by e-mail), the name, devices, signing out, deleting
//! the account with its reasons, the Terms question and the merge question. Ports account.js.
//!
//! - `AccountPane`: the Settings section "ACCOUNT" (an entity the settings page embeds); `DangerPane`: the DANGER ZONE section.
//! - `open_sheet`: the same pane as a sheet over the window (for the top bar's sign-in).
//! - `account_menu`: the small menu under the identity card.
//! - `sign_out`, `delete_data`, `ask_terms_once`, `merge_sheet`: the questions, for the pane, the menu and the app.

use crate::common::{Load, error_text};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use orbiterm_base::{t, tp};
use orbiterm_cloud::account::{self, AccountInfo, Device, Pending};
use orbiterm_ui::controls::{self, Look, button};
use orbiterm_ui::{self as ui, c, ca, em, hair, icon, layer, line, one_line, online};
use serde_json::Value;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

// The marks, in one colour (the element colours them).
const GITHUB: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="#000" d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0 0 16 8c0-4.42-3.58-8-8-8z"/></svg>"##;
const MAIL: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"><rect x="1.8" y="3.2" width="12.4" height="9.6" rx="1.6"/><path d="m2.4 4.4 5.6 4.4 5.6-4.4"/></svg>"##;
const COPY: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"><rect x="5.25" y="5.25" width="8.5" height="8.5" rx="1.5"/><path d="M10.75 5.25V3.75a1.5 1.5 0 0 0-1.5-1.5h-5.5a1.5 1.5 0 0 0-1.5 1.5v5.5a1.5 1.5 0 0 0 1.5 1.5h1.5"/></svg>"##;
const USER: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="5.4" r="2.6"/><path d="M2.8 13.6c.4-2.6 2.5-4 5.2-4s4.8 1.4 5.2 4"/></svg>"##;
const SYNC: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"><path d="M13.2 6.2A5.4 5.4 0 0 0 3 5.4M2.8 2.6v3h3M2.8 9.8A5.4 5.4 0 0 0 13 10.6M13.2 13.4v-3h-3"/></svg>"##;
const SIGNOUT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"><path d="M6.4 2.6H3.8a1 1 0 0 0-1 1v8.8a1 1 0 0 0 1 1h2.6M10 5l3 3-3 3M13 8H6.4"/></svg>"##;
const WINDOWS: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="#000" d="M1.5 2.7 6.9 2v5.2H1.5zM7.6 1.9 14.5 1v6.2H7.6zM1.5 8H6.9v5.2l-5.4-.7zM7.6 8h6.9v6.1l-6.9-1z"/></svg>"##;

/// The API's error code in words: the shared `errors.<code>`, else this page's own line, else "something went wrong".
pub fn err_text(code: &str) -> String {
    let shared = format!("errors.{code}");
    if !code.is_empty() && t(&shared) != shared {
        return t(&shared);
    }
    let own = format!("account.err.{code}");
    if !code.is_empty() && t(&own) != own {
        return t(&own);
    }
    t("account.err.generic")
}

fn is_windows(os: &str) -> bool {
    os.to_lowercase().contains("windows")
}

fn tag_text(tag: i64) -> String {
    format!("#{tag:04}")
}

/// "3 min ago" for an ISO time.
fn ago(iso: &str) -> String {
    match chrono::DateTime::parse_from_rfc3339(iso) {
        Ok(d) => ui::fmt::ago(d.timestamp_millis() as f64),
        Err(_) => String::new(),
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The pane

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    None,
    Email,
    Code,
}

pub struct AccountPane {
    info: Load<AccountInfo>,
    mode: Mode,
    email: String,
    email_input: Entity<InputState>,
    code_input: Entity<InputState>,
    msg: String,
    bad: bool,
    busy: bool,
    /// The GitHub wait: bumped to stop an older one.
    waiting: u64,
    /// Whether settings sync is on, and the app's way to switch it (the sync engine is the settings page's).
    sync: Option<(bool, Rc<dyn Fn(bool, &mut Window, &mut App)>)>,
    /// A picture of one screen (no server): never asks.
    seeded: bool,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}

impl AccountPane {
    /// Asks the server for the account at once.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self::make(Load::Loading, false, window, cx);
        this.load(window, cx);
        this
    }

    /// With the account given (for pictures and tests of one screen); nothing is asked.
    pub fn with_data(info: AccountInfo, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::make(Load::Ready(info), true, window, cx)
    }

    fn make(info: Load<AccountInfo>, seeded: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let email_input = cx.new(|cx| InputState::new(window, cx).placeholder("you@example.com"));
        let code_input = cx.new(|cx| InputState::new(window, cx).placeholder(""));
        let subs = vec![
            cx.subscribe_in(&email_input, window, |this, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    this.send_code(window, cx);
                }
            }),
            cx.subscribe_in(&code_input, window, |this, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    this.verify(window, cx);
                }
            }),
        ];
        AccountPane { info, mode: Mode::None, email: String::new(), email_input, code_input, msg: String::new(), bad: false, busy: false, waiting: 0, sync: None, seeded, focus: cx.focus_handle(), _subs: subs }
    }

    /// Shows the "sync settings across your computers" row, and says what a click on it does.
    pub fn with_sync(mut self, on: bool, change: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.sync = Some((on, Rc::new(change)));
        self
    }

    pub fn set_sync(&mut self, on: bool, cx: &mut Context<Self>) {
        if let Some((now, _)) = self.sync.as_mut() {
            *now = on;
            cx.notify();
        }
    }

    /// Opens the e-mail form (the menu's "Sign in with e-mail…").
    pub fn show_email(&mut self, cx: &mut Context<Self>) {
        self.mode = Mode::Email;
        cx.notify();
    }

    pub fn account(&self) -> Option<&AccountInfo> {
        self.info.ready()
    }

    fn say(&mut self, msg: impl Into<String>, bad: bool, cx: &mut Context<Self>) {
        self.msg = msg.into();
        self.bad = bad;
        cx.notify();
    }

    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.seeded {
            return;
        }
        let task = online::ask(cx, account::get);
        cx.spawn_in(window, async move |this, cx| {
            let got = task.await;
            let _ = this.update_in(cx, |this, window, cx| this.loaded(got, window, cx));
        })
        .detach();
    }

    fn loaded(&mut self, got: Result<AccountInfo, orbiterm_cloud::ApiError>, window: &mut Window, cx: &mut Context<Self>) {
        match got {
            Ok(info) => {
                let new_pending = info.pending.as_ref().is_some_and(|p| self.info.ready().and_then(|a| a.pending.as_ref()).is_none_or(|w| w.id != p.id));
                if new_pending && let Some(p) = info.pending.clone() {
                    merge_sheet(p, Some(cx.weak_entity()), window, cx);
                }
                ask_terms_once(&info, window, cx);
                self.info = Load::Ready(info);
            }
            Err(e) => {
                if self.info.ready().is_none() {
                    self.info = Load::Failed(e.code.as_str().to_owned());
                }
            }
        }
        cx.notify();
    }

    /// The account came back from a call that carries it.
    fn took(&mut self, info: AccountInfo, window: &mut Window, cx: &mut Context<Self>) {
        let new_pending = info.pending.as_ref().is_some_and(|p| self.info.ready().and_then(|a| a.pending.as_ref()).is_none_or(|w| w.id != p.id));
        if new_pending && let Some(p) = info.pending.clone() {
            merge_sheet(p, Some(cx.weak_entity()), window, cx);
        }
        self.info = Load::Ready(info);
        cx.notify();
    }

    // ----- GitHub -----

    fn github(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.say(t("account.github.opening"), false, cx);
        let task = online::ask(cx, account::github_start);
        let was = self.info.ready().map(|a| (a.signed_in, a.github.clone()));
        self.waiting += 1;
        let ticket = self.waiting;
        cx.spawn_in(window, async move |this, cx| {
            let url = match task.await {
                Ok(url) => url,
                Err(e) => {
                    let _ = this.update(cx, |this, cx| this.say(err_text(e.code.as_str()), true, cx));
                    return;
                }
            };
            let opened = this.update(cx, |this, cx| {
                cx.open_url(&url);
                this.say(t("account.github.finish"), false, cx);
            });
            if opened.is_err() {
                return;
            }
            let mut waited = std::time::Duration::ZERO;
            loop {
                cx.background_executor().timer(account::POLL_EVERY).await;
                waited += account::POLL_EVERY;
                let mut stop = waited > account::POLL_FOR;
                let got = cx.update(|_, cx| online::ask(cx, account::get)).ok();
                let Some(got) = got else { return };
                let got = got.await;
                let live = this.update_in(cx, |this, window, cx| {
                    if this.waiting != ticket {
                        return false;
                    }
                    if stop {
                        this.say("", false, cx);
                        return false;
                    }
                    if let Ok(info) = got {
                        if let Some(why) = info.github_failed.clone() {
                            this.took(info, window, cx);
                            this.say(err_text(&why), true, cx);
                            return false;
                        }
                        let changed = was.as_ref().is_none_or(|(s, g)| *s != info.signed_in || *g != info.github) || info.pending.is_some();
                        if changed {
                            this.took(info, window, cx);
                            this.signed_in(window, cx);
                            return false;
                        }
                    }
                    true
                });
                stop = !matches!(live, Ok(true));
                if stop {
                    return;
                }
            }
        })
        .detach();
    }

    fn signed_in(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.mode = Mode::None;
        self.say("", false, cx);
        let Some(a) = self.info.ready() else { return };
        if a.pending.is_some() {
            return;
        }
        let who = a.github.clone().or_else(|| a.email.clone());
        layer::toast(who.map_or_else(|| t("account.toast.signedIn"), |w| tp("account.toast.signedInAs", &[("who", &w)])), cx);
    }

    // ----- the e-mail code -----

    fn send_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if self.mode == Mode::Email {
            self.email = self.email_input.read(cx).value().trim().to_owned();
        }
        if self.email.is_empty() {
            return;
        }
        if !account::email_ok(&self.email) {
            return self.say(err_text("bad_email"), true, cx);
        }
        self.busy = true;
        self.say(t("account.code.sending"), false, cx);
        let email = self.email.clone();
        let task = online::ask(cx, move |c| account::email_start(c, &email));
        cx.spawn_in(window, async move |this, cx| {
            let got = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match got {
                    Err(e) => this.say(err_text(e.code.as_str()), true, cx),
                    Ok(()) => {
                        this.mode = Mode::Code;
                        let email = this.email.clone();
                        this.code_input.update(cx, |s, cx| {
                            s.set_placeholder(tp("account.code.placeholder", &[("email", &email)]), window, cx);
                            s.focus(window, cx);
                        });
                        this.say(tp("account.code.sent", &[("email", &email)]), false, cx);
                    }
                }
            });
        })
        .detach();
    }

    fn verify(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(code) = account::clean_code(&self.code_input.read(cx).value()) else { return };
        self.busy = true;
        self.say(t("account.code.checking"), false, cx);
        let email = self.email.clone();
        let task = online::ask(cx, move |c| account::email_verify(c, &email, &code));
        cx.spawn_in(window, async move |this, cx| {
            let got = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match got {
                    Err(e) => this.say(err_text(e.code.as_str()), true, cx),
                    Ok((result, info)) => {
                        this.took(info, window, cx);
                        this.mode = Mode::None;
                        if result == "merge" {
                            this.say("", false, cx);
                        } else {
                            this.signed_in(window, cx);
                        }
                    }
                }
            });
        })
        .detach();
    }

    fn remove(&mut self, id: String, os: String, window: &mut Window, cx: &mut Context<Self>) {
        let task = online::ask(cx, move |c| account::remove_device(c, &id));
        cx.spawn_in(window, async move |this, cx| {
            let got = task.await;
            let _ = this.update_in(cx, |this, window, cx| match got {
                Ok(info) => {
                    this.took(info, window, cx);
                    let device = t(if is_windows(&os) { "account.dev.win" } else { "account.dev.mac" });
                    layer::toast(tp("account.dev.removed", &[("device", &device)]), cx);
                }
                Err(e) => layer::toast(err_text(e.code.as_str()), cx),
            });
        })
        .detach();
    }

    fn hint_no(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let task = online::ask(cx, account::clear_hint);
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(info) = task.await {
                let _ = this.update_in(cx, |this, window, cx| this.took(info, window, cx));
            }
        })
        .detach();
    }

    // ----- drawing -----

    fn ghost(&self, id: &'static str, label: String, mark: Option<&'static str>) -> Stateful<Div> {
        let b = button(id, label, Look::Plain);
        match mark {
            Some(m) => b.child(icon(m, 1.0, c("txt2"))),
            None => b,
        }
    }

    fn status_line(&self) -> Option<Div> {
        (!self.msg.is_empty()).then(|| div().mt(em(0.6)).text_color(if self.bad { c("red") } else { c("accent-soft") }).text_size(em(0.95)).child(self.msg.clone()))
    }

    fn mail_form(&self) -> Option<Div> {
        let (prompt, input) = match self.mode {
            Mode::None => return None,
            Mode::Email => ("@", &self.email_input),
            Mode::Code => ("#", &self.code_input),
        };
        let go = if self.mode == Mode::Email { t("account.sendCode") } else { t("account.signIn") };
        let (id, busy) = (if self.mode == Mode::Email { "send" } else { "verify" }, self.busy);
        let mut b = button(id, go, Look::Main);
        b = if busy { controls::off(b) } else { b };
        Some(
            div()
                .flex()
                .items_center()
                .gap(em(0.6))
                .mt(em(0.8))
                .child(div().flex_1().child(ui::field(Input::new(input)).child(div().absolute().left(em(0.7)).text_color(c("accent")).child(prompt))))
                .child(b),
        )
    }

    fn signed_out(&self, a: &AccountInfo, cx: &mut Context<Self>) -> Div {
        let mut buttons = div().flex().flex_wrap().gap(em(0.6)).mt(em(0.9));
        if a.methods.github {
            buttons = buttons.child(self.ghost("github", t("account.signInGithub"), Some(GITHUB)).on_click(cx.listener(|this, _, window, cx| this.github(window, cx))));
        }
        if a.methods.email {
            buttons = buttons.child(self.ghost("email", t("account.signInEmail"), Some(MAIL)).on_click(cx.listener(|this, _, _, cx| {
                this.mode = if this.mode == Mode::Email { Mode::None } else { Mode::Email };
                this.say("", false, cx);
            })));
        }
        div()
            .child(div().text_color(c("txt3")).child(t("account.why")))
            .child(buttons)
            .children(self.mail_form())
            .children(self.status_line())
            .child(div().mt(em(1.0)).text_color(c("dim")).text_size(em(0.9)).child(t("account.msgs")))
    }

    fn device(&self, d: &Device, cx: &mut Context<Self>) -> Div {
        let os = d.os.clone().unwrap_or_default();
        let name = t(if d.current { "account.dev.this" } else if is_windows(&os) { "account.dev.win" } else { "account.dev.mac" });
        let mut sub = if os.is_empty() { t("account.dev.unknown") } else { os.clone() };
        if let Some(app) = d.app.as_deref().filter(|a| !a.is_empty()) {
            sub = format!("{sub} · {}", tp("account.dev.app", &[("version", app)]));
        }
        let seen = if d.current { t("account.dev.inUse") } else { d.last_seen.as_deref().map(ago).unwrap_or_default() };
        let id = d.id.clone();
        let row = div()
            .flex()
            .items_center()
            .gap(em(0.8))
            .px(em(0.8))
            .py(em(0.6))
            .rounded(em(0.4))
            .border_1()
            .border_color(if d.current { ca("accent", 0.5) } else { hair() })
            .bg(if d.current { ca("accent", 0.07) } else { black().opacity(0.18) })
            .child(div().w(em(1.4)).flex().justify_center().text_color(c("txt3")).child(icon(if is_windows(&os) { WINDOWS } else { USER }, 1.1, c("txt3"))))
            .child(div().flex_1().min_w_0().child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).child(name)).child(one_line(sub).text_color(c("txt3")).text_size(em(0.88))))
            .child(div().text_color(if d.current { c("accent-soft") } else { c("dim") }).text_size(em(0.88)).child(seen));
        if d.current {
            row
        } else {
            row.child(button(SharedString::from(format!("rm-{id}")), t("common.remove"), Look::Danger).tooltip(ui::tip(t("account.dev.removeTitle"))).on_click(cx.listener(move |this, _, window, cx| this.remove(id.clone(), os.clone(), window, cx))))
        }
    }

    fn signed_in_view(&self, a: &AccountInfo, cx: &mut Context<Self>) -> Div {
        let mut who = div().flex().flex_wrap().items_center().gap(em(0.6)).child(div().text_color(c("green")).font_weight(FontWeight::BOLD).child(format!("✓ {}", t("account.signedIn"))));
        if let Some(g) = &a.github {
            who = who.child(icon(GITHUB, 1.0, c("txt2"))).child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).child(g.clone()));
        }
        if let (Some(_), Some(_)) = (&a.github, &a.email) {
            who = who.child(div().text_color(c("dim")).child("·"));
        }
        if let Some(e) = &a.email {
            who = who.child(icon(MAIL, 1.0, c("txt2"))).child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).child(e.clone()));
        }
        let hint = a.email_hint.clone().filter(|_| self.mode == Mode::None).map(|email| {
            let mail = email.clone();
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(em(0.6))
                .mt(em(0.8))
                .p(em(0.8))
                .rounded(em(0.4))
                .border_1()
                .border_color(ca("accent", 0.4))
                .child(div().flex_1().min_w(em(14.0)).text_color(c("txt2")).child(tp("account.hint", &[("email", &email)]).replace("<b>", "").replace("</b>", "")))
                .child(button("hintsend", t("account.sendCode"), Look::Main).on_click(cx.listener(move |this, _, window, cx| {
                    this.email = mail.clone();
                    this.mode = Mode::Email;
                    this.send_code(window, cx);
                })))
                .child(button("hintno", t("account.hint.no"), Look::Plain).on_click(cx.listener(|this, _, window, cx| this.hint_no(window, cx))))
        });
        let mut add = div().flex().flex_wrap().gap(em(0.6)).mt(em(0.8));
        let mut any = false;
        if a.email.is_none() && a.email_hint.is_none() {
            any = true;
            add = add.child(self.ghost("email", t("account.addEmail"), Some(MAIL)).on_click(cx.listener(|this, _, _, cx| {
                this.mode = if this.mode == Mode::Email { Mode::None } else { Mode::Email };
                this.say("", false, cx);
            })));
        }
        if a.github.is_none() && a.methods.github {
            any = true;
            add = add.child(self.ghost("github", t("account.addGithub"), Some(GITHUB)).on_click(cx.listener(|this, _, window, cx| this.github(window, cx))));
        }
        let mut devices: Vec<&Device> = a.devices.iter().filter(|d| d.current).collect();
        devices.extend(a.devices.iter().filter(|d| !d.current));
        let sync = self.sync.as_ref().map(|(on, change)| {
            let change = change.clone();
            controls::row(t("account.sync.title"), t("account.sync.hint"), controls::switch("sync", *on, t("account.sync.switchTitle"), move |v, window, cx| change(v, window, cx)))
        });
        div()
            .child(who)
            .children(hint)
            .children(any.then_some(add))
            .children(self.mail_form())
            .child(div().flex().flex_col().gap(em(0.45)).mt(em(0.9)).children(devices.into_iter().map(|d| self.device(d, cx))))
            .children(sync)
            .children(self.status_line())
            .child(div().mt(em(1.0)).text_color(c("dim")).text_size(em(0.9)).child(t("account.msgs")))
            .child(div().flex().justify_end().mt(em(1.0)).child(button("signout", t("account.signOutHere"), Look::Plain).on_click(cx.listener(|_, _, window, cx| sign_out(window, cx)))))
    }
}

impl Focusable for AccountPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for AccountPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match self.info.clone() {
            Load::Loading => div().text_color(c("dim")).child(t("account.loading")),
            Load::Failed(code) => div().text_color(c("red")).child(err_text(&code)),
            Load::Ready(a) if !a.signed_in => self.signed_out(&a, cx),
            Load::Ready(a) => self.signed_in_view(&a, cx),
        };
        div().track_focus(&self.focus).w_full().child(body)
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The account as a sheet

struct Sheet {
    pane: Entity<AccountPane>,
    focus: FocusHandle,
}

/// The account pane in a sheet over the window (the top bar's sign-in).
pub fn open_sheet(window: &mut Window, cx: &mut App) {
    let pane = cx.new(|cx| AccountPane::new(window, cx));
    open_sheet_with(pane, window, cx);
}

/// The same, over a pane that is made already (a picture of one screen).
pub fn open_sheet_with(pane: Entity<AccountPane>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| Sheet { pane, focus: cx.focus_handle() });
    layer::sheet(view, window, cx);
}

impl Focusable for Sheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Sheet {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        layer::frame(t("settings.account"), 38.0).track_focus(&self.focus).child(self.pane.clone()).child(
            div().flex().justify_end().child(button("close", t("common.close"), Look::Plain).on_click(|_, window, cx| layer::close_sheet(window, cx))),
        )
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The danger zone

pub struct DangerPane {
    all: Option<bool>,
}

impl DangerPane {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let task = online::ask(cx, account::get);
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(info) = task.await {
                let _ = this.update(cx, |this, cx| {
                    this.all = Some(info.signed_in);
                    cx.notify();
                });
            }
        })
        .detach();
        DangerPane { all: None }
    }

    /// For pictures: signed in or a guest, nothing asked.
    pub fn with_data(signed_in: bool) -> Self {
        DangerPane { all: Some(signed_in) }
    }
}

impl Render for DangerPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(all) = self.all else { return div() };
        let what = format!("{} · {}", t(if all { "account.danger.whatAccount" } else { "account.danger.whatData" }), t("account.danger.chatsStay"));
        div()
            .child(div().pt(em(1.6)).pb(em(0.5)).text_color(c("red")).font_weight(FontWeight::BOLD).child(t("account.danger.title")))
            .child(
                div().rounded(em(0.5)).border_1().border_color(ca("red", 0.5)).px(em(1.0)).child(controls::row(
                    t(if all { "account.danger.deleteAccount" } else { "account.danger.deleteData" }),
                    what,
                    button("delete", t(if all { "account.danger.deleteAccountBtn" } else { "account.danger.deleteDataBtn" }), Look::Danger).on_click(cx.listener(|_, _, window, cx| delete_data(window, cx))),
                )),
            )
            .child(
                div()
                    .mt(em(0.6))
                    .flex()
                    .gap(em(0.5))
                    .text_color(c("txt3"))
                    .text_size(em(0.9))
                    .child(div().id("privacy").cursor_pointer().text_color(c("accent-soft")).child(t("account.privacy")).on_click(|_, _, cx| cx.open_url("https://orbiterm.dev/privacy/")))
                    .child("·")
                    .child(div().id("terms").cursor_pointer().text_color(c("accent-soft")).child(t("account.terms")).on_click(|_, _, cx| cx.open_url("https://orbiterm.dev/terms/"))),
            )
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Signing out

/// "Sign out on this computer?", then the sign-out. This computer goes on as a guest.
pub fn sign_out(window: &mut Window, cx: &mut App) {
    let task = online::ask(cx, account::get);
    window.spawn(cx, async move |cx| {
        let Ok(info) = task.await else {
            let _ = cx.update(|_, cx| layer::toast_error(err_text("offline"), cx));
            return;
        };
        if !info.signed_in {
            return;
        }
        let many = info.devices.len() > 1;
        let name = info.name.clone().unwrap_or_default();
        let _ = cx.update(|window, cx| {
            let text = format!("{} {}", t(if many { "account.signOut.bodyMany" } else { "account.signOut.body" }), tp("account.signOut.guest", &[("name", &name)]));
            ui::ask::confirm(t("account.signOut.title"), text, t("account.signOut.btn"), window, cx, move |_, cx| do_sign_out(cx));
        });
    })
    .detach();
}

fn do_sign_out(cx: &mut App) {
    let Some(on) = online::Online::global(cx) else { return layer::toast_error(err_text("offline"), cx) };
    let cloud = on.read(cx).cloud.clone();
    cx.spawn(async move |cx| {
        let run = cloud.clone();
        let got = cx.background_spawn(async move { run.sign_out() }).await;
        let _ = cx.update(|cx| match got {
            Ok(()) => {
                let s = cloud.state();
                let name = match (&s.hacker_name, s.tag) {
                    (Some(n), Some(t)) => format!("{n}{}", tag_text(t)),
                    _ => t("account.guest"),
                };
                layer::toast(tp("account.toast.signedOut", &[("name", &name)]), cx);
            }
            Err(e) => layer::toast_error(err_text(e.code.as_str()), cx),
        });
    })
    .detach();
}

// ---------------------------------------------------------------------------------------------------------------------
// Deleting the account (or a guest's data)

struct LeaveSheet {
    all: bool,
    devices: usize,
    github: Option<String>,
    email: Option<String>,
    days: i64,
    reasons: Vec<(String, String)>,
    picked: Option<String>,
    words: Entity<TextareaState>,
    busy: bool,
    focus: FocusHandle,
}

/// "Delete your account?" with what happens, an optional reason, and the delete button.
pub fn delete_data(window: &mut Window, cx: &mut App) {
    let task = online::ask(cx, account::get);
    let reasons = online::ask(cx, account::leave_reasons);
    window.spawn(cx, async move |cx| {
        let info = task.await.unwrap_or_default();
        let _ = cx.update(|window, cx| {
            let sheet = cx.new(|cx| LeaveSheet::new(&info, window, cx));
            layer::sheet(sheet.clone(), window, cx);
            let weak = sheet.downgrade();
            cx.spawn(async move |cx| {
                if let Ok(v) = reasons.await {
                    let _ = weak.update(cx, |s, cx| s.take_reasons(&v, cx));
                }
            })
            .detach();
        });
    })
    .detach();
}

/// The sheet for an account that is already known (pictures, tests of one screen).
pub fn leave_sheet_with(info: &AccountInfo, window: &mut Window, cx: &mut App) {
    let sheet = cx.new(|cx| LeaveSheet::new(info, window, cx));
    layer::sheet(sheet, window, cx);
}

impl LeaveSheet {
    fn new(info: &AccountInfo, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let words = cx.new(|cx| TextareaState::new(window, cx));
        let defaults = ["not_using", "broken", "missing", "privacy", "other_account"].map(|id| (id.to_owned(), t(&format!("account.reason.{id}"))));
        LeaveSheet {
            all: info.signed_in,
            devices: info.devices.len(),
            github: info.github.clone(),
            email: info.email.clone(),
            days: 30,
            reasons: defaults.into(),
            picked: None,
            words,
            busy: false,
            focus: cx.focus_handle(),
        }
    }

    fn take_reasons(&mut self, v: &Value, cx: &mut Context<Self>) {
        if let Some(d) = v.get("days").and_then(Value::as_i64).filter(|d| *d > 0) {
            self.days = d;
        }
        if self.picked.is_none() {
            let got: Vec<(String, String)> = crate::common::list(v, "reasons").iter().map(|r| (crate::common::s(r, "id"), crate::common::s(r, "label"))).filter(|(i, _)| !i.is_empty()).collect();
            if !got.is_empty() {
                self.reasons = got;
            }
        }
        cx.notify();
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(on) = online::Online::global(cx) else { return layer::toast_error(err_text("offline"), cx) };
        self.busy = true;
        cx.notify();
        let reason = self.picked.clone().unwrap_or_default();
        let text = if reason == "other" { self.words.read(cx).value().trim().chars().take(1000).collect() } else { String::new() };
        let (all, days) = (self.all, self.days);
        let cloud = on.read(cx).cloud.clone();
        cx.spawn_in(window, async move |this, cx| {
            let got = cx.background_spawn(async move { cloud.delete_account(&reason, &text) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match got {
                    Ok(()) => {
                        layer::close_sheet(window, cx);
                        layer::toast(if all { tp("account.toast.accountDeleted", &[("days", &days.to_string())]) } else { t("account.toast.dataDeleted") }, cx);
                    }
                    Err(e) => {
                        let text = if e.code.as_str() == "last_admin" { t("account.err.last_admin") } else { err_text(e.code.as_str()) };
                        layer::toast_error(text, cx);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn fact(head: String, body: String) -> Div {
        div().child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).child(head)).child(div().text_color(c("txt2")).child(body))
    }
}

impl Focusable for LeaveSheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for LeaveSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let days = self.days.to_string();
        let n = self.devices;
        let back = [self.github.as_ref().map(|g| tp("account.leave.viaGithub", &[("name", g)])), self.email.as_ref().map(|e| tp("account.leave.viaEmail", &[("email", e)]))].into_iter().flatten().collect::<Vec<_>>().join(&t("account.leave.or"));
        let facts = if self.all {
            let r#where = tp(if n > 2 { "account.leave.where.many" } else if n == 2 { "account.leave.where.two" } else { "account.leave.where.one" }, &[("n", &n.to_string())]);
            vec![
                Self::fact(t("account.leave.now"), tp("account.leave.nowAll", &[("where", &r#where)])),
                Self::fact(t("account.leave.changed"), tp("account.leave.changedBody", &[("back", &back), ("days", &days)])),
                Self::fact(tp("account.leave.afterHead", &[("days", &days)]), t("account.leave.afterAll")),
            ]
        } else {
            vec![Self::fact(t("account.leave.now"), t("account.leave.nowGuest")), Self::fact(tp("account.leave.afterHead", &[("days", &days)]), t("account.leave.afterGuest"))]
        };
        let mut options: Vec<(String, String)> = self.reasons.clone();
        options.push(("other".into(), t("account.reason.other")));
        let rows = options.into_iter().enumerate().map(|(i, (id, label))| {
            let on = self.picked.as_deref() == Some(id.as_str());
            div()
                .id(("reason", i))
                .flex()
                .items_center()
                .gap(em(0.6))
                .py(em(0.2))
                .cursor_pointer()
                .aria_label(label.clone())
                .child(div().size(em(1.0)).flex_none().rounded_full().border_1().border_color(if on { c("accent") } else { ca("accent", 0.5) }).flex().items_center().justify_center().child(div().when(on, |d| d.size(em(0.5)).rounded_full().bg(c("accent")))))
                .child(div().text_color(if on { c("hi") } else { c("txt2") }).child(label))
                .on_click(cx.listener(move |this, _, _, cx| {
                    // A second click on the picked reason takes it back.
                    this.picked = if this.picked.as_deref() == Some(id.as_str()) { None } else { Some(id.clone()) };
                    cx.notify();
                }))
        });
        let other = self.picked.as_deref() == Some("other");
        let mut go = button("go", t(if self.all { "account.leave.btnAccount" } else { "account.leave.btnData" }), Look::Danger);
        go = if self.busy { controls::off(go) } else { go.on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx))) };
        layer::frame(t(if self.all { "account.leave.titleAccount" } else { "account.leave.titleData" }), 40.0)
            .track_focus(&self.focus)
            .child(div().flex().flex_col().gap(em(0.6)).children(facts))
            .child(
                div()
                    .mt(em(0.4))
                    .child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).child(format!("{} ({})", t("account.leave.why"), t("account.leave.optional"))))
                    .children(rows)
                    .when(other, |d| {
                        d.child(div().mt(em(0.5)).child(div().text_color(c("txt3")).text_size(em(0.9)).child(t("account.leave.words"))).child(
                            div().h(em(6.0)).p(em(0.5)).border_1().border_color(hair()).rounded(em(0.35)).bg(black().opacity(0.22)).child(Textarea::new(&self.words)),
                        ))
                    })
                    .child(div().mt(em(0.4)).text_color(c("dim")).text_size(em(0.88)).child(t(if self.all { "account.leave.noteAccount" } else { "account.leave.noteData" }))),
            )
            .child(div().text_color(c("txt3")).text_size(em(0.92)).child(t("account.leave.keep")))
            .child(div().flex().justify_end().gap(em(0.6)).child(button("no", t("common.cancel"), Look::Plain).on_click(|_, window, cx| layer::close_sheet(window, cx))).child(go))
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Merging: which name stays

struct MergeSheet {
    p: Pending,
    keep: Option<bool>,
    busy: bool,
    pane: Option<WeakEntity<AccountPane>>,
    focus: FocusHandle,
}

/// The question a sign-in that met another account asks: which name and settings stay. `pane` is told the answer.
pub fn merge_sheet(p: Pending, pane: Option<WeakEntity<AccountPane>>, window: &mut Window, cx: &mut App) {
    if p.mine.is_null() || p.theirs.is_null() {
        return;
    }
    let back = crate::common::b(&p.theirs, "deleted");
    let sheet = cx.new(|cx| MergeSheet { keep: back.then_some(false), p, busy: false, pane, focus: cx.focus_handle() });
    layer::sheet(sheet, window, cx);
}

impl MergeSheet {
    fn back(&self) -> bool {
        crate::common::b(&self.p.theirs, "deleted")
    }

    fn side(&self, who: &Value, mine: bool, label: String, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.keep == Some(mine);
        let tag = crate::common::int(who, "tag");
        div()
            .id(if mine { "keep-mine" } else { "keep-theirs" })
            .flex_1()
            .min_w_0()
            .p(em(0.9))
            .rounded(em(0.5))
            .border_1()
            .border_color(if on { c("accent") } else { line() })
            .bg(if on { ca("accent", 0.12) } else { black().opacity(0.18) })
            .cursor_pointer()
            .aria_label(format!("{label}: {}", crate::common::s(who, "name")))
            .child(div().text_color(c("dim")).text_size(em(0.85)).child(label))
            .child(div().flex().items_baseline().gap(em(0.3)).child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(em(1.15)).child(crate::common::s(who, "name"))).child(div().text_color(c("dim")).child(tag_text(tag))))
            .child(div().text_color(c("txt2")).child(format!("{} · {}", tp("account.merge.level", &[("level", &crate::common::int(who, "level").to_string())]), crate::common::s(who, "rank"))))
            .child(div().text_color(c("txt3")).text_size(em(0.88)).child(format!(
                "{} · {} · {}",
                tp("account.merge.hours", &[("hours", &orbiterm_base::i18n::grouped(crate::common::n(who, "hours").round() as i64))]),
                tp("account.merge.friends", &[("count", &crate::common::int(who, "friends").to_string())]),
                tp("account.merge.computers", &[("count", &crate::common::int(who, "devices").to_string())]),
            )))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.keep = Some(mine);
                cx.notify();
            }))
    }

    fn merge(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(keep_mine) = self.keep else { return };
        self.busy = true;
        cx.notify();
        let (id, back) = (self.p.id.clone(), self.back());
        let task = online::ask(cx, move |c| account::merge(c, &id, keep_mine));
        cx.spawn_in(window, async move |this, cx| {
            let got = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                layer::close_sheet(window, cx);
                match got {
                    Ok(info) => {
                        let name = format!("{}{}", info.name.clone().unwrap_or_default(), tag_text(info.tag.unwrap_or(0)));
                        layer::toast(tp(if back { "account.toast.back" } else { "account.toast.merged" }, &[("name", &name)]), cx);
                        if let Some(p) = this.pane.as_ref().and_then(WeakEntity::upgrade) {
                            p.update(cx, |p, cx| p.took(info, window, cx));
                        }
                    }
                    Err(e) => layer::toast(err_text(e.code.as_str()), cx),
                }
            });
        })
        .detach();
    }

    fn not_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.p.id.clone();
        let task = online::ask(cx, move |c| account::merge_cancel(c, &id));
        let pane = self.pane.clone();
        layer::close_sheet(window, cx);
        cx.spawn_in(window, async move |_, cx| {
            if let (Ok(info), Some(p)) = (task.await, pane.and_then(|p| p.upgrade())) {
                let _ = cx.update(|window, cx| p.update(cx, |p, cx| p.took(info, window, cx)));
            }
        })
        .detach();
    }
}

impl Focusable for MergeSheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for MergeSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let back = self.back();
        let via = if self.p.kind == "github" { "github" } else { "email" };
        let until = crate::common::opt(&self.p.theirs, "keptUntil").map(|s| crate::common::date_of(&s)).unwrap_or_default();
        let (mine, theirs) = (self.p.mine.clone(), self.p.theirs.clone());
        let (title, body, fine, go_label) = if back {
            (
                t("account.merge.back.title"),
                if until.is_empty() { t(&format!("account.merge.back.body.{via}")) } else { tp(&format!("account.merge.back.body.{via}.until"), &[("until", &until)]) },
                vec![t("account.merge.back.f1"), t("account.merge.f.hours"), t("account.merge.f.freed")],
                t("account.merge.back.btn"),
            )
        } else {
            (t("account.merge.join.title"), t(&format!("account.merge.join.body.{via}")), vec![t("account.merge.f.hours"), t("account.merge.join.f1"), t("account.merge.f.freed")], t("account.merge.btn"))
        };
        let sides = if back {
            div().flex().gap(em(0.8)).child(self.side(&theirs, false, t("account.merge.deleted"), cx)).child(self.side(&mine, true, t("account.dev.this"), cx))
        } else {
            div().flex().gap(em(0.8)).child(self.side(&mine, true, t("account.dev.this"), cx)).child(self.side(&theirs, false, t("account.merge.other"), cx))
        };
        let mut go = button("merge", if self.busy { t("account.merge.merging") } else { go_label }, Look::Main);
        go = if self.keep.is_none() || self.busy { controls::off(go) } else { go.on_click(cx.listener(|this, _, window, cx| this.merge(window, cx))) };
        // Esc does nothing here: "not now" drops the merge, a stray key must not decide.
        layer::frame(title, 40.0)
            .track_focus(&self.focus)
            .child(div().text_color(c("txt2")).child(body))
            .child(sides)
            .child(div().flex().flex_col().gap(em(0.2)).text_color(c("txt3")).text_size(em(0.92)).children(fine.into_iter().map(|f| div().child(format!("· {f}")))))
            .child(div().flex().justify_end().gap(em(0.6)).child(button("notnow", t("account.notNow"), Look::Plain).on_click(cx.listener(|this, _, window, cx| this.not_now(window, cx)))).child(go))
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The Terms of Use

static TERMS_SHOWN: AtomicBool = AtomicBool::new(false);

/// Once per launch: an account with a name that hasn't agreed to the current Terms is asked ("not now" asks again at the next
/// launch). Call it after the account is loaded; the pane does it itself.
pub fn ask_terms_once(info: &AccountInfo, window: &mut Window, cx: &mut App) {
    if info.name.as_deref().is_none_or(str::is_empty) || info.terms.current == 0 || info.terms.accepted >= info.terms.current {
        return;
    }
    if TERMS_SHOWN.swap(true, Ordering::Relaxed) {
        return;
    }
    terms_sheet(info.terms.current, window, cx);
}

/// The question itself, whatever was asked before (pictures).
pub fn terms_sheet(version: i64, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| TermsSheet { version, busy: false, focus: cx.focus_handle() });
    layer::sheet(view, window, cx);
}

struct TermsSheet {
    version: i64,
    busy: bool,
    focus: FocusHandle,
}

impl Focusable for TermsSheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TermsSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let version = self.version;
        let mut agree = button("agree", t("account.terms.agree"), Look::Main);
        agree = if self.busy {
            controls::off(agree)
        } else {
            agree.on_click(cx.listener(move |this, _, window, cx| {
                this.busy = true;
                cx.notify();
                let task = online::ask(cx, move |c| account::accept_terms(c, version));
                cx.spawn_in(window, async move |this, cx| {
                    let got = task.await;
                    let _ = this.update_in(cx, |this, window, cx| match got {
                        Ok(_) => layer::close_sheet(window, cx),
                        Err(e) => {
                            this.busy = false;
                            layer::toast_error(err_text(e.code.as_str()), cx);
                            cx.notify();
                        }
                    });
                })
                .detach();
            }))
        };
        layer::frame(t("account.terms.title"), 38.0)
            .track_focus(&self.focus)
            .child(div().text_color(c("txt2")).child(format!("{} {}", t("account.terms.p1"), t("account.terms.p2"))))
            .child(
                div()
                    .flex()
                    .gap(em(0.5))
                    .text_color(c("accent-soft"))
                    .child(div().id("privacy").cursor_pointer().child(t("account.privacy")).on_click(|_, _, cx| cx.open_url("https://orbiterm.dev/privacy/")))
                    .child(div().text_color(c("dim")).child("·"))
                    .child(div().id("terms").cursor_pointer().child(t("account.terms")).on_click(|_, _, cx| cx.open_url("https://orbiterm.dev/terms/"))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(em(0.6))
                    .child(div().id("delete").cursor_pointer().text_color(c("red")).text_size(em(0.92)).child(t("account.terms.delete")).on_click(|_, window, cx| {
                        layer::close_sheet(window, cx);
                        delete_data(window, cx);
                    }))
                    .child(div().flex_1())
                    // "Not now" is what Esc does too, and what has the focus: a stray Enter mustn't agree.
                    .child(button("later", t("account.notNow"), Look::Plain).on_click(|_, window, cx| layer::close_sheet(window, cx)))
                    .child(agree),
            )
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The account menu, under the identity card

/// What the menu asks of the app (Settings and the sync are the app's).
pub enum MenuEvent {
    Settings,
    /// Settings sync switched to this.
    Sync(bool),
    /// "Sign in with GitHub": the pane's flow, or the app's.
    Github,
    /// "Sign in with e-mail…": opens Settings on the e-mail form.
    Email,
    Status(String),
}

pub struct MenuOptions {
    /// Your status ("online", "idle", "dnd", "invisible"), when the app knows it; None leaves the row out.
    pub status: Option<String>,
    /// Settings sync on or off; None leaves the row out.
    pub sync: Option<bool>,
}

pub struct AccountMenu {
    a: AccountInfo,
    opts: MenuOptions,
    at: Point<Pixels>,
    focus: FocusHandle,
    status_open: bool,
}

impl EventEmitter<DismissEvent> for AccountMenu {}
impl EventEmitter<MenuEvent> for AccountMenu {}

/// Opens the menu at `at` (under the card). The caller keeps it and drops it on `DismissEvent`; the account is read from the
/// server by the caller (`account::get`) or given.
pub fn account_menu(a: AccountInfo, opts: MenuOptions, at: Point<Pixels>, window: &mut Window, cx: &mut App) -> Entity<AccountMenu> {
    let menu = cx.new(|cx| AccountMenu { a, opts, at, focus: cx.focus_handle(), status_open: false });
    window.focus(&menu.read(cx).focus.clone(), cx);
    menu
}

impl AccountMenu {
    fn item(&self, id: &'static str, mark: &'static str, label: String, tail: Option<String>, cx: &mut Context<Self>, act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static) -> Stateful<Div> {
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(em(0.6))
            .px(em(0.8))
            .py(em(0.4))
            .rounded(em(0.3))
            .cursor_pointer()
            .text_color(c("txt"))
            .hover(|s| s.bg(ca("accent", 0.22)).text_color(c("hi")))
            .aria_label(label.clone())
            .child(icon(mark, 1.0, c("txt3")))
            .child(div().flex_1().child(label))
            .children(tail.map(|t| div().text_color(c("dim")).child(t)))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.emit(DismissEvent);
                act(this, window, cx);
            }))
    }
}

impl Focusable for AccountMenu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for AccountMenu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let a = self.a.clone();
        let name = a.name.clone().unwrap_or_default();
        let handle = format!("{name}{}", tag_text(a.tag.unwrap_or(0)));
        let line_text = if a.signed_in {
            let who = a.github.as_ref().map_or_else(|| a.email.clone().unwrap_or_default(), |g| format!("GitHub · {g}"));
            let mut s = format!("✓ {} · {who}", t("account.signedIn"));
            if a.devices.len() > 1 {
                s = format!("{s} · {}", tp("account.menu.computers", &[("count", &a.devices.len().to_string())]));
            }
            s
        } else {
            t("account.menu.guest")
        };
        let avatar = ui::controls::avatar(if a.signed_in { a.avatar.as_deref() } else { None }, &name, 2.6, cx);
        let copy = handle.clone();
        let head = div()
            .flex()
            .items_center()
            .gap(em(0.4))
            .child(
                div()
                    .id("me")
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(em(0.7))
                    .px(em(0.6))
                    .py(em(0.5))
                    .rounded(em(0.3))
                    .cursor_pointer()
                    .hover(|s| s.bg(ca("accent", 0.14)))
                    .tooltip(ui::tip(t("account.menu.yourProfile")))
                    .aria_label(t("account.menu.yourProfile"))
                    .child(avatar)
                    .child(
                        div()
                            .min_w_0()
                            .child(div().flex().items_baseline().gap(em(0.3)).child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).child(name.clone())).child(div().text_color(c("dim")).child(tag_text(a.tag.unwrap_or(0)))))
                            .child(one_line(line_text).text_color(c("txt3")).text_size(em(0.85))),
                    )
                    .on_click(cx.listener(|_, _, window, cx| {
                        cx.emit(DismissEvent);
                        crate::open_profile("me", window, cx);
                    })),
            )
            .child(ui::icon_button("copy", COPY, t("account.menu.copyLabel")).tooltip(ui::tip(t("account.menu.copyTitle"))).on_click(cx.listener(move |_, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                cx.emit(DismissEvent);
            })));
        let sep = || div().h(px(1.0)).my(em(0.3)).bg(ca("accent", 0.18));
        let status = self.opts.status.clone().map(|now| {
            let label = |s: &str| t(&format!("social.presence.{s}"));
            let mut col = div().child(
                div()
                    .id("status")
                    .flex()
                    .items_center()
                    .gap(em(0.6))
                    .px(em(0.8))
                    .py(em(0.4))
                    .rounded(em(0.3))
                    .cursor_pointer()
                    .text_color(c("txt"))
                    .hover(|s| s.bg(ca("accent", 0.22)))
                    .tooltip(ui::tip(t("account.menu.statusTitle")))
                    .aria_label(t("account.menu.statusTitle"))
                    .child(div().size(em(0.7)).rounded_full().bg(status_color(&now)))
                    .child(div().flex_1().child(label(&now)))
                    .child(div().text_color(c("dim")).child(if self.status_open { "▾" } else { "▸" }))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.status_open = !this.status_open;
                        cx.notify();
                    })),
            );
            if self.status_open {
                col = col.children(orbiterm_cloud::leaderboard::STATUSES.iter().map(|s| {
                    let id = (*s).to_owned();
                    div()
                        .id(SharedString::from(format!("st-{s}")))
                        .flex()
                        .items_center()
                        .gap(em(0.6))
                        .pl(em(2.0))
                        .pr(em(0.8))
                        .py(em(0.3))
                        .rounded(em(0.3))
                        .cursor_pointer()
                        .text_color(if *s == now { c("hi") } else { c("txt2") })
                        .hover(|d| d.bg(ca("accent", 0.22)))
                        .child(div().size(em(0.6)).rounded_full().bg(status_color(s)))
                        .child(div().flex_1().child(label(s)))
                        .child(div().text_color(c("accent")).child(if *s == now { "✓" } else { "" }))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(MenuEvent::Status(id.clone()));
                            cx.emit(DismissEvent);
                        }))
                }));
            }
            col.child(sep())
        });
        let mut list = div().flex().flex_col().child(head).child(sep()).children(status);
        list = list.child(self.item("profile", USER, t("account.menu.profile"), None, cx, |_, window, cx| crate::open_profile("me", window, cx)));
        list = list.child(self.item("settings", ui::icons::GEAR, t("account.menu.settings"), None, cx, |_, _, cx| cx.emit(MenuEvent::Settings)));
        if a.signed_in {
            if let Some(on) = self.opts.sync {
                list = list.child(self.item("sync", SYNC, t("account.menu.sync"), Some(t(if on { "common.on" } else { "common.off" })), cx, move |_, _, cx| cx.emit(MenuEvent::Sync(!on))));
            }
            list = list.child(self.item("signout", SIGNOUT, t("account.signOutHere"), None, cx, |_, window, cx| sign_out(window, cx)));
        } else {
            if a.methods.github || a.methods.email {
                list = list.child(sep());
            }
            if a.methods.github {
                list = list.child(self.item("github", GITHUB, t("account.signInGithub"), None, cx, |_, _, cx| cx.emit(MenuEvent::Github)));
            }
            if a.methods.email {
                list = list.child(self.item("email", MAIL, t("account.menu.email"), None, cx, |_, _, cx| cx.emit(MenuEvent::Email)));
            }
        }
        let list = list
            .track_focus(&self.focus)
            .key_context("Menu")
            .on_key_down(cx.listener(|_, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    cx.emit(DismissEvent);
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(DismissEvent)))
            .occlude()
            .w(em(23.0))
            .p(em(0.35))
            .rounded(em(0.5))
            .border_1()
            .border_color(line())
            .bg(c("panel"))
            .shadow_lg()
            .font_family(ui::mono());
        deferred(anchored().position(self.at).snap_to_window_with_margin(px(8.0)).child(list)).with_priority(2)
    }
}

fn status_color(status: &str) -> Hsla {
    match status {
        "online" => c("green"),
        "idle" => c("warn"),
        "dnd" => c("red"),
        _ => c("dim"),
    }
}

/// Used by the pictures: the error text of a code is read from `common` too.
pub fn _error_text(code: &str) -> String {
    error_text(code)
}

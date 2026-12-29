//! The account (account.js): signing in (GitHub in the browser, or a code by e-mail), the account's computers, signing out,
//! deleting it with its reasons, and the questions it asks: the Terms, and which name stays when two accounts merge.
//!
//! - `AccountPane`: Settings > Account; `open_sheet`: its middle part as a sheet over the window.
//! - `account_menu`: the menu under you in the top bar.
//! - `sign_out`, `delete_data`, `ask_terms_once`: the questions, for the pane, the menu and the app.
//!
//! Who you are signed in as is `mine::Mine::account`, the one of the program.

use crate::common::{self, b, int, opt, rich, s, sans, text_if, u};
use crate::mine::{self, Mine, mine};
use crate::privacy::{group, hint as small, note, row};
use crate::profile;
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Escape, Input, InputEvent, InputState, Textarea, TextareaState};
use orbiterm_base::{prefs, t, tp};
use orbiterm_cloud::account::{self, AccountInfo, Device, Pending};
use orbiterm_cloud::xp;
use orbiterm_ui::controls::{self, Look};
use orbiterm_ui::online::{self, Online};
use orbiterm_ui::backdrop::{BackdropExt, MENU};
use orbiterm_ui::shape::pointer;
use orbiterm_ui::{self as ui, c, ca, icon, layer, mono, one_line, tip};
use orbiterm_ui_messages::{parts, store::Messages};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const GITHUB: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="#000" d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0 0 16 8c0-4.42-3.58-8-8-8z"/></svg>"##;
const MAIL: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"><rect x="1.8" y="3.2" width="12.4" height="9.6" rx="1.6"/><path d="m2.4 4.4 5.6 4.4 5.6-4.4"/></svg>"##;
const COPY: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"><rect x="5.25" y="5.25" width="8.5" height="8.5" rx="1.5"/><path d="M10.75 5.25V3.75a1.5 1.5 0 0 0-1.5-1.5h-5.5a1.5 1.5 0 0 0-1.5 1.5v5.5a1.5 1.5 0 0 0 1.5 1.5h1.5"/></svg>"##;
const USER: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="5.4" r="2.6"/><path d="M2.8 13.6c.4-2.6 2.5-4 5.2-4s4.8 1.4 5.2 4"/></svg>"##;
const ACCOUNT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="6.4"/><circle cx="8" cy="6.4" r="2.2"/><path d="M3.8 12.7c.6-1.8 2.2-2.8 4.2-2.8s3.6 1 4.2 2.8"/></svg>"##;
const SYNC: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"><path d="M13.2 6.2A5.4 5.4 0 0 0 3 5.4M2.8 2.6v3h3M2.8 9.8A5.4 5.4 0 0 0 13 10.6M13.2 13.4v-3h-3"/></svg>"##;
const SIGNOUT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"><path d="M6.4 2.6H3.8a1 1 0 0 0-1 1v8.8a1 1 0 0 0 1 1h2.6M10 5l3 3-3 3M13 8H6.4"/></svg>"##;
const WINDOWS: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.2"><path d="M2 2h12v12H2zM8 2v12M2 8h12"/></svg>"##;
const LAPTOP: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="10" height="7" rx="1"/><path d="M1.5 12.8h13"/></svg>"##;

/// The API's error code in words: the shared `errors.<code>`, else this page's own line, else "something went wrong".
pub fn err_text(code: &str) -> String {
    text_if(&format!("errors.{code}")).or_else(|| text_if(&format!("account.err.{code}"))).unwrap_or_else(|| t("account.err.generic"))
}

fn is_windows(os: Option<&str>) -> bool {
    os.is_some_and(|os| os.to_lowercase().contains("windows"))
}

fn handle(a: &AccountInfo) -> String {
    format!("{}{}", a.name.as_deref().unwrap_or_default(), xp::tag_text(a.tag))
}

/// The state of the program has the name and the level of the account it is in now.
fn refresh_cloud(cx: &App) {
    if let Some(o) = Online::global(cx) {
        o.read(cx).cloud.kick();
    }
}

/// Runs `then` with the account, asked for when it isn't known yet; a word when it can't be.
fn with_account(window: &mut Window, cx: &mut App, then: impl FnOnce(AccountInfo, &mut Window, &mut App) + 'static) {
    if let Some(a) = mine(cx).read(cx).account.clone() {
        return then(a, window, cx);
    }
    let task = online::ask(cx, account::get);
    window
        .spawn(cx, async move |cx| {
            let got = task.await;
            let _ = cx.update(|window, cx| match got {
                Ok(a) => {
                    mine(cx).update(cx, |m, cx| m.set_account(a.clone(), cx));
                    then(a, window, cx);
                }
                Err(e) => layer::toast_error(err_text(&e.code), cx),
            });
        })
        .detach();
}

// ---------------------------------------------------------------------------------------------------------------------
// The settings sync's switch (the sync itself is the app's)

struct SyncSwitch(Rc<dyn Fn(bool, &mut App)>);
impl Global for SyncSwitch {}

/// What a click on "sync settings across your computers" does. Without it the row isn't there.
pub fn set_sync(change: impl Fn(bool, &mut App) + 'static, cx: &mut App) {
    cx.set_global(SyncSwitch(Rc::new(change)));
}

fn sync_on() -> bool {
    prefs::string("sync.on").as_deref() != Some("0")
}

// ---------------------------------------------------------------------------------------------------------------------
// Signing in: it goes on while Settings is closed

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    None,
    Email,
    Code,
}

struct Flow {
    mode: Mode,
    email: String,
    msg: String,
    bad: bool,
    busy: bool,
    /// Waiting for the browser; a new one ends it.
    wait: Option<Task<()>>,
    /// The merge that was asked about.
    asked: Option<String>,
}

struct FlowGlobal(Entity<Flow>);
impl Global for FlowGlobal {}

fn flow(cx: &mut App) -> Entity<Flow> {
    if let Some(f) = cx.try_global::<FlowGlobal>() {
        return f.0.clone();
    }
    let f = cx.new(|_| Flow { mode: Mode::None, email: String::new(), msg: String::new(), bad: false, busy: false, wait: None, asked: None });
    cx.set_global(FlowGlobal(f.clone()));
    f
}

/// Signs in with GitHub: the browser does it, and this program follows for ten minutes.
pub fn github(cx: &mut App) {
    flow(cx).update(cx, Flow::github);
}

impl Flow {
    fn say(&mut self, msg: impl Into<String>, bad: bool, cx: &mut Context<Self>) {
        self.msg = msg.into();
        self.bad = bad;
        cx.notify();
    }

    fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.mode = mode;
        self.say("", false, cx);
    }

    fn github(&mut self, cx: &mut Context<Self>) {
        self.say(t("account.github.opening"), false, cx);
        let was = mine(cx).read(cx).account.as_ref().map(|a| (a.signed_in, a.github.clone()));
        let start = online::ask(cx, account::github_start);
        self.wait = Some(cx.spawn(async move |this, cx| {
            match start.await {
                // The browser is opened at GitHub's own page and nowhere else.
                Ok(url) if !url.starts_with("https://github.com/login/oauth/authorize?") => {
                    let _ = this.update(cx, |this, cx| this.say(t("notes.si.githubOff"), true, cx));
                    return;
                }
                Ok(url) => _ = this.update(cx, |this, cx| {
                    cx.open_url(&url);
                    this.say(t("account.github.finish"), false, cx);
                }),
                Err(e) => {
                    let _ = this.update(cx, |this, cx| this.say(err_text(&e.code), true, cx));
                    return;
                }
            }
            let until = Instant::now() + account::POLL_FOR;
            while Instant::now() < until {
                cx.background_executor().timer(account::POLL_EVERY).await;
                let Ok(ask) = this.update(cx, |_, cx| online::ask(cx, account::get)) else { return };
                let Ok(info) = ask.await else { continue };
                let done = this.update(cx, |this, cx| {
                    let failed = info.github_failed.clone();
                    let changed = info.pending.is_some() || was.as_ref().is_none_or(|(signed, github)| *signed != info.signed_in || *github != info.github);
                    if failed.is_some() || changed {
                        mine(cx).update(cx, |m, cx| m.set_account(info, cx));
                    }
                    match failed {
                        Some(why) => this.say(err_text(&why), true, cx),
                        None if changed => this.signed_in(cx),
                        None => return false,
                    }
                    true
                });
                if !matches!(done, Ok(false)) {
                    return;
                }
            }
            let _ = this.update(cx, |this, cx| this.say("", false, cx));
        }));
    }

    fn signed_in(&mut self, cx: &mut Context<Self>) {
        self.set_mode(Mode::None, cx);
        let Some(a) = mine(cx).read(cx).account.clone().filter(|a| a.pending.is_none()) else { return };
        layer::toast(a.github.or(a.email).map_or_else(|| t("account.toast.signedIn"), |who| tp("account.toast.signedInAs", &[("who", &who)])), cx);
        refresh_cloud(cx);
    }

    /// Sends a code to `email`; the one typed before when it is empty.
    fn send_code(&mut self, email: &str, cx: &mut Context<Self>) {
        self.email = email.trim().to_owned();
        if self.busy || self.email.is_empty() {
            return;
        }
        if !account::email_ok(&self.email) {
            return self.say(err_text("bad_email"), true, cx);
        }
        self.busy = true;
        self.say(t("account.code.sending"), false, cx);
        let email = self.email.clone();
        let task = online::ask(cx, move |c| account::email_start(c, &email));
        cx.spawn(async move |this, cx| {
            let got = task.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match got {
                    Err(e) => this.say(err_text(&e.code), true, cx),
                    Ok(()) => {
                        this.mode = Mode::Code;
                        this.say(tp("account.code.sent", &[("email", &this.email)]), false, cx);
                    }
                }
            });
        })
        .detach();
    }

    fn verify(&mut self, code: &str, cx: &mut Context<Self>) {
        let Some(code) = account::clean_code(code).filter(|_| !self.busy) else { return };
        self.busy = true;
        self.say(t("account.code.checking"), false, cx);
        let email = self.email.clone();
        let task = online::ask(cx, move |c| account::email_verify(c, &email, &code));
        cx.spawn(async move |this, cx| {
            let got = task.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match got {
                    Err(e) => this.say(err_text(&e.code), true, cx),
                    Ok((_, info)) => {
                        mine(cx).update(cx, |m, cx| m.set_account(info, cx));
                        this.signed_in(cx);
                    }
                }
            });
        })
        .detach();
    }
}

/// A sign-in met another account and nobody was asked yet which name stays.
pub(crate) fn to_ask(cx: &mut App) -> Option<Pending> {
    let p = mine(cx).read(cx).account.as_ref()?.pending.clone()?;
    (flow(cx).read(cx).asked.as_ref() != Some(&p.id) && p.mine.is_object() && p.theirs.is_object()).then_some(p)
}

pub(crate) fn ask_pending(window: &mut Window, cx: &mut App) {
    if let Some(p) = to_ask(cx) {
        flow(cx).update(cx, |f, _| f.asked = Some(p.id.clone()));
        merge_sheet(p, window, cx);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Settings > Account

pub struct AccountPane {
    mine: Entity<Mine>,
    flow: Entity<Flow>,
    email: Entity<InputState>,
    code: Entity<InputState>,
    /// Only how you sign in, for the sheet: no profile row, no danger zone.
    short: bool,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}

impl AccountPane {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (mine, flow) = (mine(cx), flow(cx));
        mine.update(cx, |m, cx| m.load_account(true, cx));
        let email = cx.new(|cx| InputState::new(window, cx).placeholder("you@example.com"));
        let code = cx.new(|cx| InputState::new(window, cx));
        let mut mode = Mode::None;
        let subs = vec![
            cx.observe_in(&mine, window, |_, _, window, cx| {
                ask_pending(window, cx);
                if let Some(a) = crate::mine::mine(cx).read(cx).account.clone().filter(|_| !layer::has_sheet(window, cx)) {
                    ask_terms_once(&a, window, cx);
                }
                cx.notify();
            }),
            cx.observe_in(&flow, window, move |this, flow, window, cx| {
                let now = flow.read(cx).mode;
                if std::mem::replace(&mut mode, now) != now {
                    this.show_field(window, cx);
                }
                cx.notify();
            }),
            cx.subscribe_in(&email, window, |this, _, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    this.send_code(cx);
                }
            }),
            cx.subscribe_in(&code, window, |this, _, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    this.verify(cx);
                }
            }),
        ];
        let mut this = AccountPane { mine, flow, email, code, short: false, focus: cx.focus_handle(), _subs: subs };
        this.show_field(window, cx);
        this
    }

    /// The field that is asked for now takes the keyboard.
    fn show_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (mode, email) = {
            let f = self.flow.read(cx);
            (f.mode, f.email.clone())
        };
        match mode {
            Mode::None => {}
            Mode::Email => self.email.update(cx, |s, cx| {
                s.set_value(email, window, cx);
                s.focus(window, cx);
            }),
            Mode::Code => self.code.update(cx, |s, cx| {
                s.set_value("", window, cx);
                s.set_placeholder(tp("account.code.placeholder", &[("email", &email)]), window, cx);
                s.focus(window, cx);
            }),
        }
    }

    fn send_code(&mut self, cx: &mut Context<Self>) {
        let email = self.email.read(cx).value();
        self.flow.update(cx, |f, cx| f.send_code(&email, cx));
    }

    fn verify(&mut self, cx: &mut Context<Self>) {
        let code = self.code.read(cx).value();
        self.flow.update(cx, |f, cx| f.verify(&code, cx));
    }

    /// A call that answers with the account as it is now.
    fn change(&mut self, call: impl FnOnce(&orbiterm_cloud::client::Client) -> orbiterm_cloud::client::ApiResult<AccountInfo> + Send + 'static, done: Option<String>, cx: &mut Context<Self>) {
        let task = online::ask(cx, call);
        cx.spawn(async move |this, cx| {
            let got = task.await;
            let _ = this.update(cx, |this, cx| match got {
                Ok(info) => {
                    this.mine.update(cx, |m, cx| m.set_account(info, cx));
                    if let Some(done) = done {
                        layer::toast(done, cx);
                    }
                }
                Err(e) => layer::toast_error(err_text(&e.code), cx),
            });
        })
        .detach();
    }

    // ----- drawing -----

    /// "Sign in with …", or the smaller "add …" once signed in.
    fn way(&self, id: &'static str, label: String, mark: &'static str, big: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let b = outline(id, "").when(big, |d| d.h(u(38.4)).text_size(u(14.0))).gap(u(if big { 9.0 } else { 6.0 })).child(icon(mark, 1.2, c("accent-pale"))).child(label.clone()).aria_label(label);
        b.on_click(cx.listener(move |this, _, _, cx| {
            this.flow.update(cx, |f, cx| if id == "github" { f.github(cx) } else { f.set_mode(if f.mode == Mode::Email { Mode::None } else { Mode::Email }, cx) });
        }))
    }

    fn form(&self, cx: &mut Context<Self>) -> Option<Div> {
        let f = self.flow.read(cx);
        let (busy, code) = (f.busy, f.mode == Mode::Code);
        let (prompt, field, label) = match f.mode {
            Mode::None => return None,
            Mode::Email => ("@", &self.email, t("account.sendCode")),
            Mode::Code => ("#", &self.code, t("account.signIn")),
        };
        let field = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(u(9.0))
            .h(u(38.4))
            .px(u(12.0))
            .border_1()
            .border_color(ca("accent", 0.4))
            .bg(black().opacity(0.42))
            .font_family(mono())
            .child(div().text_color(c("accent")).font_weight(FontWeight::BOLD).child(prompt))
            .child(div().flex_1().min_w_0().child(Input::new(field)));
        let go = outline(if code { "verify" } else { "send" }, label);
        let go = if busy { controls::off(go) } else { go.on_click(cx.listener(move |this, _, _, cx| if code { this.verify(cx) } else { this.send_code(cx) })) };
        Some(div().flex().items_center().gap(u(8.0)).child(field).child(go))
    }

    fn device(&self, d: &Device, cx: &mut Context<Self>) -> Div {
        let windows = is_windows(d.os.as_deref());
        let kind = t(if windows { "account.dev.win" } else { "account.dev.mac" });
        let name = if d.current { t("account.dev.this") } else { kind.clone() };
        let mut about = d.os.clone().filter(|o| !o.is_empty()).unwrap_or_else(|| t("account.dev.unknown"));
        if let Some(app) = d.app.as_deref().filter(|a| !a.is_empty()) {
            about = format!("{about} · {}", tp("account.dev.app", &[("version", app)]));
        }
        let seen = if d.current { t("account.dev.inUse") } else { d.last_seen.as_deref().and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok()).map(|at| orbiterm_ui_community::common::since(at.timestamp_millis() as f64)).unwrap_or_default() };
        let id = d.id.clone();
        div()
            .flex()
            .items_center()
            .gap(u(10.0))
            .px(u(12.0))
            .py(u(8.0))
            .rounded(u(8.0))
            .border_1()
            .border_color(ca("accent", if d.current { 0.4 } else { 0.14 }))
            .child(icon(if windows { WINDOWS } else { LAPTOP }, 1.12, c("accent-soft")))
            .child(div().flex_1().min_w_0().child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).child(name)).child(one_line(about).text_color(c("dim")).text_size(u(12.0))))
            .child(div().flex_none().text_color(c("dim")).text_size(u(12.0)).child(seen))
            .when(!d.current, |r| {
                r.child(outline(SharedString::from(format!("rm-{id}")), t("common.remove")).tooltip(tip(t("account.dev.removeTitle"))).on_click(cx.listener(move |this, _, _, cx| {
                    let id = id.clone();
                    this.change(move |c| account::remove_device(c, &id), Some(tp("account.dev.removed", &[("device", &kind)])), cx);
                })))
            })
    }

    fn signed_out(&self, a: &AccountInfo, cx: &mut Context<Self>) -> Div {
        let github = a.methods.github.then(|| self.way("github", t("account.signInGithub"), GITHUB, true, cx));
        let email = a.methods.email.then(|| self.way("email", t("account.signInEmail"), MAIL, true, cx));
        body().child(div().text_color(c("txt2")).line_height(relative(1.5)).child(t("account.why"))).child(div().flex().flex_wrap().gap(u(8.0)).children(github).children(email)).children(self.form(cx))
    }

    fn signed_in(&self, a: &AccountInfo, cx: &mut Context<Self>) -> Div {
        let name = |mark, text: &String| div().flex().items_center().gap(u(6.0)).min_w_0().child(icon(mark, 1.2, c("txt"))).child(one_line(text.clone()).text_color(c("hi")).font_weight(FontWeight::BOLD));
        let who = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(u(8.0))
            .child(div().px(u(8.0)).py(u(1.0)).rounded_full().bg(ca("green", 0.14)).text_color(c("green")).font_weight(FontWeight::BOLD).child(format!("✓ {}", t("account.signedIn"))))
            .children(a.github.as_ref().map(|g| name(GITHUB, g)))
            .when(a.github.is_some() && a.email.is_some(), |d| d.child(div().text_color(c("dim")).child("·")))
            .children(a.email.as_ref().map(|e| name(MAIL, e)));
        let mode = self.flow.read(cx).mode;
        // GitHub says an address of theirs is another account's: joined once a code to that address proves it.
        let hint = a.email_hint.clone().filter(|_| mode == Mode::None).map(|email| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(u(8.0))
                .p(u(10.0))
                .rounded(u(8.0))
                .border_1()
                .border_color(ca("accent", 0.4))
                .child(div().flex_1().min_w(u(200.0)).text_color(c("txt2")).child(rich(&tp("account.hint", &[("email", &email)]), FontWeight::BOLD)))
                .child(outline("hintsend", t("account.sendCode")).on_click(cx.listener(move |this, _, _, cx| this.flow.update(cx, |f, cx| f.send_code(&email, cx)))))
                .child(outline("hintno", t("account.hint.no")).on_click(cx.listener(|this, _, _, cx| this.change(account::clear_hint, None, cx))))
        });
        let email = (a.email.is_none() && a.email_hint.is_none()).then(|| self.way("email", t("account.addEmail"), MAIL, false, cx));
        let github = (a.github.is_none() && a.methods.github).then(|| self.way("github", t("account.addGithub"), GITHUB, false, cx));
        let add = (email.is_some() || github.is_some()).then(|| div().flex().flex_wrap().gap(u(8.0)).children(email).children(github));
        let devices: Vec<Div> = a.devices.iter().filter(|d| d.current).chain(a.devices.iter().filter(|d| !d.current)).map(|d| self.device(d, cx)).collect();
        let this = cx.weak_entity();
        let sync = cx.try_global::<SyncSwitch>().map(|s| s.0.clone()).map(|change| {
            let switch = common::switch("sync", sync_on(), true, t("account.sync.switchTitle"), move |on, cx| {
                change(on, cx);
                let _ = this.update(cx, |_, cx| cx.notify());
            });
            row(t("account.sync.title"), small(t("account.sync.hint")), false, switch)
        });
        body().child(who).children(hint).children(add).children(self.form(cx)).child(div().flex().flex_col().gap(u(4.0)).children(devices)).children(sync)
    }

    /// The box of how you sign in, whoever you are now.
    fn account(&self, cx: &mut Context<Self>) -> Div {
        let m = self.mine.read(cx);
        let a = match (&m.account, &m.account_failed) {
            (Some(a), _) => a.clone(),
            (None, Some(code)) => return body().child(div().text_color(c("red")).child(err_text(code))),
            (None, None) => return body().child(div().text_color(c("txt2")).child(t("account.loading"))),
        };
        let f = self.flow.read(cx);
        let status = (!f.msg.is_empty()).then(|| div().text_color(c(if f.bad { "red" } else { "accent-soft" })).child(f.msg.clone()));
        let main = if a.signed_in { self.signed_in(&a, cx) } else { self.signed_out(&a, cx) };
        main.children(status)
            .child(div().text_color(c("txt3")).text_size(u(12.5)).line_height(relative(1.5)).child(t("account.msgs")))
            .when(a.signed_in, |d| d.child(div().flex().child(outline("signout", t("account.signOutHere")).on_click(|_, window, cx| sign_out(window, cx)))))
    }

    /// Deleting has its own place at the very end, apart from what is used every day.
    fn danger(&self, cx: &mut Context<Self>) -> Option<Div> {
        let all = self.mine.read(cx).account.as_ref()?.signed_in;
        let about = format!("{} · {}", t(if all { "account.danger.whatAccount" } else { "account.danger.whatData" }), t("account.danger.chatsStay"));
        let size = u(11.0);
        let go = outline_in("red", "delete", t(if all { "account.danger.deleteAccountBtn" } else { "account.danger.deleteDataBtn" })).on_click(|_, window, cx| delete_data(window, cx));
        Some(
            div()
                .mt(u(30.0))
                .child(ui::shape::spaced(&common::upper(&t("account.danger.title")), 0.16, size).mb(u(8.0)).ml(u(2.0)).text_color(c("red")).font_family(mono()).font_weight(FontWeight::BOLD).text_size(size).line_height(relative(1.2)))
                .child(div().px(u(16.0)).rounded(u(10.0)).border_1().border_color(ca("red", 0.4)).bg(ca("red", 0.05)).child(row(t(if all { "account.danger.deleteAccount" } else { "account.danger.deleteData" }), small(about), false, go)))
                .child(note(String::new()).flex().gap(u(5.0)).child(web("privacy")).child("·").child(web("terms"))),
        )
    }
}

fn body() -> Div {
    div().flex().flex_col().gap(u(12.0)).font_family(sans()).text_size(u(14.0)).text_color(c("txt"))
}

/// Settings' button: one quiet outline.
fn outline(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    outline_in("accent", id, label)
}

fn outline_in(color: &'static str, id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    let label = label.into();
    let (ink, lit) = if color == "red" { (c("red"), c("red")) } else { (c("accent-pale"), c("hi")) };
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .h(u(32.0))
        .px(u(14.0))
        .rounded(u(7.0))
        .border_1()
        .border_color(ca(color, 0.5))
        .bg(ca(color, 0.06))
        .text_color(ink)
        .text_size(u(13.0))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .cursor(pointer())
        .role(Role::Button)
        .tab_index(0)
        .hover(move |s| s.border_color(c(color)).bg(ca(color, 0.18)).text_color(lit))
        .focus_visible(move |s| s.border_color(ink).text_color(lit))
        .when(!label.is_empty(), |d| d.aria_label(label.clone()).child(label))
}

/// The Privacy Notice or the Terms of Use, on the web.
fn web(page: &'static str) -> Stateful<Div> {
    div()
        .id(page)
        .role(Role::Link)
        .tab_index(0)
        .cursor(pointer())
        .text_color(c("accent-soft"))
        .hover(|s| s.text_color(c("hi")).underline())
        .focus_visible(|s| s.text_color(c("hi")).underline())
        .child(t(&format!("account.{page}")))
        .on_click(move |_, _, cx| cx.open_url(&format!("{}/{page}/", mine::SITE)))
}

impl Focusable for AccountPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for AccountPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let account = self.account(cx);
        if self.short {
            return div().track_focus(&self.focus).w_full().child(account);
        }
        let edit = outline("edit", t("settings.profile.edit")).on_click(|_, window, cx| profile::open_with("me", profile::Opts { edit: true, ..Default::default() }, window, cx));
        div()
            .track_focus(&self.focus)
            .w_full()
            .child(group("settings.g.profile", vec![row(t("settings.profile.name"), small(t("settings.profile.hint")), false, edit)]))
            .child(group("settings.g.account", vec![div().py(u(14.0)).child(account).into_any_element()]))
            .children(self.danger(cx))
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Signing in over the window

struct Sheet {
    pane: Entity<AccountPane>,
}

/// How you sign in, in a sheet over the window.
pub fn open_sheet(window: &mut Window, cx: &mut App) {
    let pane = cx.new(|cx| AccountPane { short: true, ..AccountPane::new(window, cx) });
    let view = cx.new(|_| Sheet { pane });
    layer::sheet(view, window, cx);
}

impl Focusable for Sheet {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.pane.focus_handle(cx)
    }
}

impl Render for Sheet {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        layer::frame(t("settings.pane.account"), 41.0)
            .on_action(|_: &Escape, window, cx| layer::close_sheet(window, cx))
            .child(self.pane.clone())
            .child(div().flex().justify_end().child(answer("close", t("common.close"), Look::Plain).on_click(|_, window, cx| layer::close_sheet(window, cx))))
    }
}

/// A button of a question.
fn answer(id: &'static str, label: String, look: Look) -> Stateful<Div> {
    common::act(id, label, look).font_family(mono())
}

// ---------------------------------------------------------------------------------------------------------------------
// Signing out

struct SignOut {
    name: String,
    many: bool,
    /// Cancel has the keyboard: a stray Enter doesn't sign out.
    focus: FocusHandle,
}

/// "Sign out on this computer?", then the sign-out: this computer goes on as a guest.
pub fn sign_out(window: &mut Window, cx: &mut App) {
    with_account(window, cx, |a, window, cx| {
        if a.signed_in {
            let view = cx.new(|cx| SignOut { name: a.name.clone().unwrap_or_default(), many: a.devices.len() > 1, focus: cx.focus_handle() });
            layer::sheet(view, window, cx);
        }
    });
}

impl Focusable for SignOut {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for SignOut {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let text = format!("{} {}", t(if self.many { "account.signOut.bodyMany" } else { "account.signOut.body" }), tp("account.signOut.guest", &[("name", &self.name)]));
        layer::frame(t("account.signOut.title"), 38.4)
            .child(div().text_color(c("dim")).line_height(relative(1.5)).child(text))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(u(8.0))
                    .child(answer("no", t("common.cancel"), Look::Plain).track_focus(&self.focus).on_click(|_, window, cx| layer::close_sheet(window, cx)))
                    .child(answer("yes", t("account.signOut.btn"), Look::Main).on_click(|_, window, cx| {
                        layer::close_sheet(window, cx);
                        do_sign_out(cx);
                    })),
            )
    }
}

fn do_sign_out(cx: &mut App) {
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

// ---------------------------------------------------------------------------------------------------------------------
// Deleting the account (or a guest's data)

struct Leave {
    a: AccountInfo,
    days: i64,
    /// (id, words); the server's when they come before one was picked.
    reasons: Vec<(String, String)>,
    picked: Option<String>,
    words: Entity<TextareaState>,
    busy: bool,
    focus: FocusHandle,
}

/// "Delete your account?": what happens, why you leave (optional), and the button that does it.
pub fn delete_data(window: &mut Window, cx: &mut App) {
    with_account(window, cx, |a, window, cx| {
        let view = cx.new(|cx| Leave::new(a, window, cx));
        layer::sheet(view, window, cx);
    });
}

impl Leave {
    fn new(a: AccountInfo, window: &mut Window, cx: &mut Context<Self>) -> Self {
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

    fn pick(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        // The question is optional: a second click takes the answer back.
        self.picked = (self.picked.as_deref() != Some(id)).then(|| id.to_owned());
        if self.picked.as_deref() == Some("other") {
            self.words.update(cx, |w, cx| w.focus(window, cx));
        }
        cx.notify();
    }

    fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
                    layer::close_sheet(window, cx);
                }
            });
        })
        .detach();
    }

    fn fact(head: String, text: String, end: bool) -> Div {
        let (edge, words) = if end { ("red", "red-soft") } else { ("accent", "accent-soft") };
        div()
            .py(u(8.0))
            .pl(u(13.0))
            .pr(u(12.0))
            .border_l_3()
            .border_color(ca(edge, if end { 1.0 } else { 0.75 }))
            .rounded_r(u(6.0))
            .bg(ca(edge, 0.085))
            .child(div().text_color(c(words)).font_weight(FontWeight::BOLD).child(head))
            .child(div().text_color(c("txt")).child(text))
    }

    fn reason(&self, i: usize, id: String, label: String, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.picked.as_deref() == Some(id.as_str());
        let dot = div().size(u(16.0)).flex_none().flex().items_center().justify_center().rounded_full().border(px(1.5)).border_color(if on { c("accent") } else { ca("accent", 0.6) }).when(on, |d| d.child(div().size(u(7.0)).rounded_full().bg(c("accent"))));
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
            .map(|d| if on { d.border_color(ca("accent", 0.75)).bg(ca("accent", 0.14)).text_color(c("hi")) } else { d.border_color(transparent_black()).hover(|s| s.bg(ca("accent", 0.09))) })
            .focus_visible(|s| s.border_color(c("accent-soft")))
            .child(dot)
            .child(div().flex_1().min_w_0().child(label))
            .on_click(cx.listener(move |this, _, window, cx| this.pick(&id, window, cx)))
    }
}

impl Focusable for Leave {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Leave {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (a, all, days) = (&self.a, self.a.signed_in, self.days.to_string());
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
            div()
                .flex()
                .flex_col()
                .gap(u(5.0))
                .mt(u(4.0))
                .ml(u(34.0))
                .child(div().text_color(c("txt2")).text_size(u(12.9)).child(t("account.leave.words")))
                .child(div().h(u(76.0)).px(u(10.0)).py(u(8.0)).rounded(u(6.0)).border_1().border_color(ca("accent", 0.45)).bg(black().opacity(0.35)).text_color(c("hi")).child(Textarea::new(&self.words)))
        });
        let why = div()
            .px(u(10.0))
            .pt(u(10.0))
            .pb(u(8.0))
            .rounded(u(8.0))
            .border_1()
            .border_color(ca("accent", 0.25))
            .bg(black().opacity(0.22))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(8.0))
                    .px(u(6.0))
                    .pb(u(6.0))
                    .child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).child(t("account.leave.why")))
                    .child(div().px(u(8.0)).py(u(1.0)).rounded_full().bg(ca("accent", 0.15)).text_color(c("accent-soft")).text_size(u(11.5)).font_weight(FontWeight::SEMIBOLD).child(t("account.leave.optional"))),
            )
            .child(div().id("reasons").role(Role::RadioGroup).aria_label(t("account.leave.why")).children(options))
            .children(words)
            .child(div().mt(u(8.0)).mx(u(8.0)).text_color(c("txt3")).text_size(u(12.6)).child(t(if all { "account.leave.noteAccount" } else { "account.leave.noteData" })));
        let mut go = common::act("go", t(if all { "account.leave.btnAccount" } else { "account.leave.btnData" }), Look::Danger);
        go = if self.busy { controls::off(go) } else { go.on_click(cx.listener(|this, _, window, cx| this.go(window, cx))) };
        let buttons = div().flex().justify_end().gap(u(8.0)).child(common::act("no", t("common.cancel"), Look::Plain).track_focus(&self.focus).on_click(|_, window, cx| layer::close_sheet(window, cx))).child(go);
        div()
            .id("leave")
            .w(u(500.0))
            .max_h(window.viewport_size().height - px(48.0))
            .overflow_y_scroll()
            .px(u(18.0))
            .pt(u(16.0))
            .pb(u(14.0))
            .rounded(u(8.0))
            .border_1()
            .border_color(ca("red", 0.6))
            .bg(c("panel"))
            .shadow_lg()
            .font_family(sans())
            .text_size(u(14.0))
            .line_height(relative(1.5))
            .on_action(|_: &Escape, window, cx| layer::close_sheet(window, cx))
            .child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(u(18.2)).line_height(relative(1.3)).child(t(if all { "account.leave.titleAccount" } else { "account.leave.titleData" })))
            .child(div().flex().flex_col().gap(u(8.0)).mt(u(12.0)).mb(u(16.0)).children(facts))
            .child(why)
            .child(div().mt(u(12.0)).mb(u(14.0)).text_color(c("txt3")).child(t("account.leave.keep")))
            .child(buttons)
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Merging: which name stays

struct Merge {
    p: Pending,
    /// This computer's name stays; None until one is picked.
    keep: Option<bool>,
    busy: bool,
    focus: FocusHandle,
}

/// The question a sign-in that met another account asks: whose name and settings stay.
fn merge_sheet(p: Pending, window: &mut Window, cx: &mut App) {
    let keep = b(&p.theirs, "deleted").then_some(false);
    let view = cx.new(|cx| Merge { keep, p, busy: false, focus: cx.focus_handle() });
    // Bare: Esc and a click beside it decide nothing. Only signing in again would bring the question back.
    layer::sheet_bare(view, window, cx);
}

impl Merge {
    fn side(&self, mine: bool, label: String, cx: &mut Context<Self>) -> Stateful<Div> {
        let who = if mine { &self.p.mine } else { &self.p.theirs };
        let on = self.keep == Some(mine);
        let count = |key: &str, field: &str| tp(key, &[("count", &int(who, field).to_string())]);
        let hours = tp("account.merge.hours", &[("hours", &orbiterm_base::i18n::grouped(common::n(who, "hours").round() as i64))]);
        let size = u(10.0);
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
            .map(|d| if on { d.border_color(c("accent")).bg(ca("accent", 0.14)) } else { d.border_color(ca("accent", 0.25)).bg(black().opacity(0.25)).hover(|s| s.border_color(ca("accent", 0.6))) })
            .focus_visible(|s| s.border_color(c("accent-pale")))
            .child(ui::shape::spaced(&common::upper(&label), 0.08, size).text_color(c("dim")).text_size(size))
            .child(div().flex().items_baseline().min_w_0().text_size(u(14.4)).child(one_line(s(who, "name")).text_color(c("hi")).font_weight(FontWeight::BOLD)).child(div().flex_none().text_color(c("accent-soft")).child(common::tag(int(who, "tag")))))
            .child(div().text_color(c("accent-soft")).child(format!("{} · {}", tp("account.merge.level", &[("level", &int(who, "level").to_string())]), s(who, "rank"))))
            .child(div().text_color(c("dim")).child(format!("{hours} · {} · {}", count("account.merge.friends", "friends"), count("account.merge.computers", "devices"))))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.keep = Some(mine);
                cx.notify();
            }))
    }

    /// "merge" with what is picked, or "not now", which drops the question.
    fn answer(&mut self, merge: bool, window: &mut Window, cx: &mut Context<Self>) {
        let keep = self.keep;
        if self.busy || merge && keep.is_none() {
            return;
        }
        self.busy = merge;
        cx.notify();
        let (id, back) = (self.p.id.clone(), b(&self.p.theirs, "deleted"));
        let task = online::ask(cx, move |c| if merge { account::merge(c, &id, keep == Some(true)) } else { account::merge_cancel(c, &id) });
        if !merge {
            layer::close_sheet(window, cx);
        }
        window
            .spawn(cx, async move |cx| {
                let got = task.await;
                let _ = cx.update(|window, cx| {
                    if merge {
                        layer::close_sheet(window, cx);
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

impl Focusable for Merge {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Merge {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let back = b(&self.p.theirs, "deleted");
        let via = if self.p.kind == "github" { "github" } else { "email" };
        let until = opt(&self.p.theirs, "keptUntil").map(|at| common::long_date(&at, false)).filter(|d| !d.is_empty());
        let here = self.side(true, t("account.dev.this"), cx);
        let (title, text, sides, facts, go) = if back {
            (
                "account.merge.back.title",
                match &until {
                    Some(until) => tp(&format!("account.merge.back.body.{via}.until"), &[("until", until)]),
                    None => t(&format!("account.merge.back.body.{via}")),
                },
                [self.side(false, t("account.merge.deleted"), cx), here],
                ["account.merge.back.f1", "account.merge.f.hours", "account.merge.f.freed"],
                "account.merge.back.btn",
            )
        } else {
            ("account.merge.join.title", t(&format!("account.merge.join.body.{via}")), [here, self.side(false, t("account.merge.other"), cx)], ["account.merge.f.hours", "account.merge.join.f1", "account.merge.f.freed"], "account.merge.btn")
        };
        let go = answer("merge", t(if self.busy { "account.merge.merging" } else { go }), Look::Main);
        let go = if self.keep.is_none() || self.busy { controls::off(go) } else { go.on_click(cx.listener(|this, _, window, cx| this.answer(true, window, cx))) };
        let frame = layer::frame(t(title), 38.4)
            .track_focus(&self.focus)
            .child(div().text_color(c("dim")).line_height(relative(1.5)).child(text))
            .child(div().id("sides").role(Role::RadioGroup).aria_label(t(title)).flex().gap(u(10.0)).children(sides))
            .child(div().flex().flex_col().text_color(c("txt2")).line_height(relative(1.6)).children(facts.map(|f| div().flex().gap(u(8.0)).child("•").child(div().flex_1().min_w_0().child(t(f))))))
            .child(div().flex().justify_end().gap(u(8.0)).child(answer("notnow", t("account.notNow"), Look::Plain).on_click(cx.listener(|this, _, window, cx| this.answer(false, window, cx)))).child(go));
        div().size_full().flex().items_center().justify_center().bg(black().opacity(0.62)).child(frame)
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The Terms of Use

static TERMS_SHOWN: AtomicBool = AtomicBool::new(false);

/// Once per launch: an account with a name that hasn't agreed to the Terms of now is asked ("not now" asks again at the next
/// launch and takes nothing away). Call it when the account is known and nothing else is asked.
pub fn ask_terms_once(info: &AccountInfo, window: &mut Window, cx: &mut App) {
    if info.name.as_deref().is_none_or(str::is_empty) || info.terms.accepted >= info.terms.current || TERMS_SHOWN.swap(true, Ordering::Relaxed) {
        return;
    }
    let version = info.terms.current;
    let view = cx.new(|cx| Terms { version, busy: false, focus: cx.focus_handle() });
    layer::sheet(view, window, cx);
}

struct Terms {
    /// The one the server says is of now.
    version: i64,
    busy: bool,
    /// "Not now" has the keyboard: the question comes by itself, and a stray Enter mustn't agree.
    focus: FocusHandle,
}

impl Terms {
    fn agree(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();
        let version = self.version;
        let task = online::ask(cx, move |c| account::accept_terms(c, version));
        cx.spawn_in(window, async move |this, cx| {
            let got = task.await;
            let _ = this.update_in(cx, |this, window, cx| match got {
                Ok(info) => {
                    mine(cx).update(cx, |m, cx| m.set_account(info, cx));
                    layer::close_sheet(window, cx);
                }
                Err(e) => {
                    this.busy = false;
                    cx.notify();
                    layer::toast_error(err_text(&e.code), cx);
                }
            });
        })
        .detach();
    }
}

impl Focusable for Terms {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Terms {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let agree = answer("agree", t("account.terms.agree"), Look::Main);
        let agree = if self.busy { controls::off(agree) } else { agree.on_click(cx.listener(|this, _, window, cx| this.agree(window, cx))) };
        let delete = div()
            .id("delete")
            .role(Role::Button)
            .tab_index(0)
            .cursor(pointer())
            .text_color(c("txt3"))
            .text_size(u(11.3))
            .underline()
            .hover(|s| s.text_color(c("red")))
            .focus_visible(|s| s.text_color(c("red")))
            .child(t("account.terms.delete"))
            .on_click(|_, window, cx| {
                layer::close_sheet(window, cx);
                delete_data(window, cx);
            });
        layer::frame(t("account.terms.title"), 38.4)
            .child(div().text_color(c("dim")).line_height(relative(1.5)).child(format!("{} {}", t("account.terms.p1"), t("account.terms.p2"))))
            .child(div().flex().gap(u(6.0)).text_color(c("txt3")).text_size(u(11.5)).child(web("privacy")).child("·").child(web("terms")))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(u(8.0))
                    .child(delete)
                    .child(div().flex().ml_auto().gap(u(8.0)).child(answer("later", t("account.notNow"), Look::Plain).track_focus(&self.focus).on_click(|_, window, cx| layer::close_sheet(window, cx))).child(agree)),
            )
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The menu under you in the top bar

/// What was picked and is the app's: Settings, the sync and your status.
pub enum MenuEvent {
    Settings,
    /// Settings sync on or off.
    Sync(bool),
    /// Settings > Account, where the e-mail form is open.
    Email,
    /// online, idle, dnd or invisible.
    Status(String),
}

pub struct MenuOptions {
    /// Your status; None leaves the row out.
    pub status: Option<String>,
    /// Settings sync on or off; None leaves the row out.
    pub sync: Option<bool>,
}

#[derive(Clone, Copy, PartialEq)]
enum Pick {
    Me,
    Copy,
    Status,
    Profile,
    Settings,
    Sync,
    SignOut,
    Github,
    Email,
}

pub struct AccountMenu {
    a: AccountInfo,
    opts: MenuOptions,
    at: Point<Pixels>,
    focus: FocusHandle,
    /// Where the keyboard was.
    before: Option<FocusHandle>,
    picked: Option<Pick>,
    /// The statuses are open beside their row; the one under the pointer or the keys.
    sub: Option<Option<usize>>,
    sub_at: Rc<Cell<Bounds<Pixels>>>,
}

impl EventEmitter<DismissEvent> for AccountMenu {}
impl EventEmitter<MenuEvent> for AccountMenu {}

/// The open menu, for the chip it hangs under.
#[derive(Default)]
struct OpenMenu {
    menu: Option<WeakEntity<AccountMenu>>,
    /// When a click beside it closed it.
    shut: Option<Instant>,
}
impl Global for OpenMenu {}

pub(crate) fn menu_open(cx: &App) -> bool {
    cx.try_global::<OpenMenu>().is_some_and(|o| o.menu.as_ref().is_some_and(|m| m.upgrade().is_some()))
}

/// The press that is on its way closed the menu.
pub(crate) fn menu_just_shut(cx: &App) -> bool {
    cx.try_global::<OpenMenu>().and_then(|o| o.shut).is_some_and(|at| at.elapsed() < Duration::from_millis(60))
}

/// Draws a view again when the menu opens or closes.
pub(crate) fn on_menu<T: 'static>(cx: &mut Context<T>) -> Subscription {
    cx.observe_global::<OpenMenu>(|_, cx| cx.notify())
}

/// Opens the menu at `at`. The caller keeps it, draws it, and drops it on `DismissEvent`.
pub fn account_menu(a: AccountInfo, opts: MenuOptions, at: Point<Pixels>, window: &mut Window, cx: &mut App) -> Entity<AccountMenu> {
    // From the keys its first row has them.
    let picked = window.last_input_was_keyboard().then_some(Pick::Me);
    let before = window.focused(cx);
    let menu = cx.new(|cx| AccountMenu { a, opts, at, focus: cx.focus_handle(), before, picked, sub: None, sub_at: Rc::default() });
    window.focus(&menu.read(cx).focus.clone(), cx);
    cx.default_global::<OpenMenu>().menu = Some(menu.downgrade());
    cx.observe_release(&menu, |_, cx| _ = cx.global_mut::<OpenMenu>()).detach();
    menu
}

impl AccountMenu {
    fn rows(&self) -> Vec<Pick> {
        let (a, o) = (&self.a, &self.opts);
        [
            (Pick::Me, true),
            (Pick::Copy, true),
            (Pick::Status, o.status.is_some()),
            (Pick::Profile, true),
            (Pick::Settings, true),
            (Pick::Sync, a.signed_in && o.sync.is_some()),
            (Pick::SignOut, a.signed_in),
            (Pick::Github, !a.signed_in && a.methods.github),
            (Pick::Email, !a.signed_in && a.methods.email),
        ]
        .into_iter()
        .filter_map(|(p, there)| there.then_some(p))
        .collect()
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(before) = self.before.take() {
            window.focus(&before, cx);
        }
        cx.emit(DismissEvent);
    }

    fn run(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        if pick == Pick::Status {
            self.sub = Some(window.last_input_was_keyboard().then_some(0));
            return cx.notify();
        }
        // The pick goes out before the menu's own end: its owner lets go of it then, and hears nothing more.
        match pick {
            Pick::Me | Pick::Profile => window.defer(cx, |window, cx| profile::open("me", window, cx)),
            Pick::Copy => {
                let text = handle(&self.a);
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                layer::toast(tp("cloud.friends.copied", &[("text", &text)]), cx);
            }
            Pick::Settings => cx.emit(MenuEvent::Settings),
            Pick::Sync => cx.emit(MenuEvent::Sync(self.opts.sync != Some(true))),
            Pick::SignOut => window.defer(cx, sign_out),
            Pick::Github => github(cx),
            Pick::Email => {
                flow(cx).update(cx, |f, cx| f.set_mode(Mode::Email, cx));
                cx.emit(MenuEvent::Email);
            }
            Pick::Status => {}
        }
        self.close(window, cx);
    }

    fn set_status(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(MenuEvent::Status(orbiterm_cloud::leaderboard::STATUSES[i].to_owned()));
        self.close(window, cx);
    }

    fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let by = |at: Option<usize>, down: bool, n: usize| match (at, down) {
            (None, true) => 0,
            (None, false) => n - 1,
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
        };
        match (ev.keystroke.key.as_str(), self.sub) {
            (key @ ("down" | "up"), Some(at)) => self.sub = Some(Some(by(at, key == "down", orbiterm_cloud::leaderboard::STATUSES.len()))),
            (key @ ("down" | "up"), None) => {
                let rows = self.rows();
                self.picked = Some(rows[by(rows.iter().position(|r| Some(*r) == self.picked), key == "down", rows.len())]);
            }
            ("enter" | "space", Some(Some(i))) => self.set_status(i, window, cx),
            ("enter" | "space", None) => {
                if let Some(p) = self.picked {
                    self.run(p, window, cx);
                }
            }
            ("right", None) if self.picked == Some(Pick::Status) => self.sub = Some(Some(0)),
            ("escape" | "left", Some(_)) => (self.sub, self.picked) = (None, Some(Pick::Status)),
            ("escape", None) => self.close(window, cx),
            ("tab", _) => {}
            _ => return,
        }
        // The page behind it must not take a step back too.
        cx.stop_propagation();
        cx.notify();
    }

    /// A place to click: the pointer over another one closes the statuses.
    fn spot(&self, pick: Pick, label: String, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.picked == Some(pick) || pick == Pick::Status && self.sub.is_some();
        div()
            .id(pick as usize)
            .flex()
            .items_center()
            .gap(u(10.0))
            .rounded(u(5.0))
            .cursor(pointer())
            .role(Role::MenuItem)
            .aria_label(label)
            .when(on, |d| d.bg(ca("accent", 0.14)).text_color(c("hi")))
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                if *over {
                    this.picked = Some(pick);
                    this.sub = (pick == Pick::Status).then_some(this.sub.flatten());
                } else if this.picked == Some(pick) {
                    this.picked = None;
                }
                cx.notify();
            }))
            .on_click(cx.listener(move |this, _, window, cx| this.run(pick, window, cx)))
    }

    fn item(&self, pick: Pick, mark: &'static str, label: String, end: Option<String>, cx: &mut Context<Self>) -> Stateful<Div> {
        self.spot(pick, label.clone(), cx).px(u(10.0)).py(u(8.0)).child(icon(mark, 1.28, c("accent-soft"))).child(div().flex_1().min_w_0().child(label)).children(end.map(|e| div().flex_none().text_color(c("dim")).child(e)))
    }

    fn statuses(&self, now: &str, font: Pixels, cx: &mut Context<Self>) -> impl IntoElement {
        let at = self.sub.flatten();
        let rows = orbiterm_cloud::leaderboard::STATUSES.iter().enumerate().map(|(i, st)| {
            let label = t(&format!("social.presence.{st}"));
            let on = *st == now;
            div()
                .id(("status", i))
                .flex()
                .items_center()
                .gap(u(10.0))
                .px(u(8.0))
                .py(u(7.0))
                .rounded(u(5.0))
                .cursor(pointer())
                .role(Role::MenuItemRadio)
                .aria_label(label.clone())
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .when(on || at == Some(i), |d| d.bg(ca("accent", if at == Some(i) { 0.24 } else { 0.16 })))
                .child(parts::dot(st, 9.0, c("panel")))
                .child(div().flex_1().min_w_0().child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).child(label)).child(div().text_color(c("dim")).text_size(font * 0.88).child(t(&format!("social.presence.{st}.hint")))))
                .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                    if *over {
                        this.sub = Some(Some(i));
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |this, _, window, cx| this.set_status(i, window, cx)))
        });
        let seen = self.sub_at.clone();
        frame(280.0, true)
            .id("statuses")
            .role(Role::Menu)
            .aria_label(t("cloud.status.yours"))
            .child(canvas(move |b, _, _| seen.set(b), |_, _, _, _| {}).absolute().inset_0())
            .children(rows)
            .backdrop(MENU.0, MENU.1, u(8.0))
    }
}

/// A small floating panel, `width` CSS pixels wide.
/// The menu's box: `.acct-menu` (nearly opaque, a soft glow) or the status list `.mn-pick` (glass, a deeper shadow).
fn frame(width: f32, glass: bool) -> Div {
    let (alpha, down, glow) = if glass { (0.8, 16.0, 0.25) } else { (0.96, 14.0, 0.18) };
    let (border, shadow) = if glass { (0.45, 0.6) } else { (0.55, 0.6) };
    div()
        .relative()
        .occlude()
        .flex()
        .flex_col()
        .w(u(width))
        .p(u(6.0))
        .rounded(u(8.0))
        .border_1()
        .border_color(ca("accent", border))
        .bg(ca("surface", alpha))
        .shadow(vec![
            BoxShadow { color: black().opacity(shadow), offset: point(px(0.0), px(down)), blur_radius: px(40.0), spread_radius: px(0.0), inset: false },
            BoxShadow { color: ca("accent", glow), offset: point(px(0.0), px(0.0)), blur_radius: px(20.0), spread_radius: px(0.0), inset: false },
        ])
}

impl Focusable for AccountMenu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for AccountMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let a = self.a.clone();
        // `font-size: 1.05em` of the page's text, which the menu hangs off.
        let font = ui::scope::em_size(window.viewport_size().width) * 1.05;
        let name = a.name.clone().unwrap_or_default();
        let about = if a.signed_in {
            let mut who = a.github.as_ref().map_or_else(|| a.email.clone().unwrap_or_default(), |g| format!("GitHub · {g}"));
            if a.devices.len() > 1 {
                who = format!("{who} · {}", tp("account.menu.computers", &[("count", &a.devices.len().to_string())]));
            }
            let ok = format!("✓ {}", t("account.signedIn"));
            let bold = vec![(0..ok.len(), HighlightStyle { color: Some(c("green")), font_weight: Some(FontWeight::BOLD), ..Default::default() })];
            div().child(StyledText::new(format!("{ok} · {who}")).with_highlights(bold))
        } else {
            div().child(t("account.menu.guest"))
        };
        let picture = a.avatar.as_deref().filter(|_| a.signed_in).and_then(|url| ui::pictures::picture(url, 108, cx));
        let face = div().flex_none().size(u(36.0)).rounded(u(2.0)).border_1().border_color(ca("accent", 0.6)).overflow_hidden();
        let face = match picture {
            Some(p) => face.child(img(p).size_full().object_fit(ObjectFit::Cover)),
            None => face
                .flex()
                .items_center()
                .justify_center()
                .bg(ca("accent", 0.16))
                .text_color(c("accent"))
                .text_size(u(16.0))
                .font_weight(FontWeight::BOLD)
                .child(name.trim().chars().next().map_or("?".to_owned(), |l| l.to_uppercase().to_string())),
        };
        let words = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(u(3.0))
            .child(div().flex().min_w_0().child(one_line(name).text_color(c("hi")).font_weight(FontWeight::BOLD)).child(div().flex_none().text_color(c("accent-soft")).child(xp::tag_text(a.tag))))
            .child(about.text_color(c("dim")).text_size(font / 1.2).line_height(relative(1.35)));
        let head = div()
            .flex()
            .items_center()
            .gap(u(4.0))
            .mb(u(4.0))
            .pb(u(4.0))
            .border_b_1()
            .border_color(ca("accent", 0.2))
            .child(self.spot(Pick::Me, format!("{}. {}", handle(&a), t("account.menu.yourProfile")), cx).flex_1().min_w_0().p(u(8.0)).tooltip(tip(t("account.menu.yourProfile"))).child(face).child(words))
            .child(self.spot(Pick::Copy, t("account.menu.copyLabel"), cx).flex_none().justify_center().size(u(30.0)).border_1().border_color(ca("accent", 0.35)).tooltip(tip(t("account.menu.copyTitle"))).child(icon(COPY, 1.12, c("txt"))));
        let rule = || div().h(px(1.0)).mx(u(2.0)).my(u(4.0)).bg(ca("accent", 0.2));
        let status = self.opts.status.clone().map(|now| {
            let label = t(&format!("social.presence.{now}"));
            let row = self
                .spot(Pick::Status, format!("{}: {label}", t("account.menu.statusTitle")), cx)
                .px(u(10.0))
                .py(u(8.0))
                .aria_expanded(self.sub.is_some())
                .tooltip(tip(t("account.menu.statusTitle")))
                .child(div().px(u(3.5)).child(parts::dot(&now, 9.0, c("panel"))))
                .child(div().flex_1().child(label))
                .child(div().text_color(c("dim")).child("▸"));
            // Beside the row, or over the menu's right part where the window ends.
            let room = window.viewport_size().width - self.at.x > u(300.0 + 11.0 + 280.0 + 8.0).to_pixels(window.rem_size());
            let sub = self.sub.is_some().then(|| div().absolute().top(u(if room { -7.0 } else { 34.0 })).left(u(if room { 300.0 } else { 10.0 })).child(self.statuses(&now, font, cx)));
            div().relative().child(row).children(sub.map(|s| deferred(s).with_priority(3)))
        });
        let mut list = frame(300.0, false).child(head);
        if let Some(status) = status {
            list = list.child(status).child(rule());
        }
        list = list.child(self.item(Pick::Profile, USER, t("account.menu.profile"), None, cx)).child(self.item(Pick::Settings, ACCOUNT, t("account.menu.settings"), None, cx));
        if a.signed_in {
            if let Some(on) = self.opts.sync {
                list = list.child(self.item(Pick::Sync, SYNC, t("account.menu.sync"), Some(t(if on { "common.on" } else { "common.off" })), cx));
            }
            list = list.child(self.item(Pick::SignOut, SIGNOUT, t("account.signOutHere"), None, cx));
        } else {
            list = list.when(a.methods.github || a.methods.email, |d| d.child(rule()));
            list = list.when(a.methods.github, |d| d.child(self.item(Pick::Github, GITHUB, t("account.signInGithub"), None, cx)));
            list = list.when(a.methods.email, |d| d.child(self.item(Pick::Email, MAIL, t("account.menu.email"), None, cx)));
        }
        let list = list
            .id("account-menu")
            .role(Role::Menu)
            .track_focus(&self.focus)
            .key_context("Menu")
            .text_color(c("txt"))
            .font_family(mono())
            .text_size(font)
            .line_height(relative(1.35))
            .on_key_down(cx.listener(|this, ev, window, cx| this.key(ev, window, cx)))
            .on_mouse_down_out(cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                if this.sub.is_some() && this.sub_at.get().contains(&ev.position) {
                    return;
                }
                cx.default_global::<OpenMenu>().shut = Some(Instant::now());
                this.close(window, cx);
            }));
        deferred(anchored().position(self.at).snap_to_window_with_margin(px(8.0)).child(list)).with_priority(2)
    }
}

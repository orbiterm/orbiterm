//! The account (account.js): signing in (GitHub in the browser, or a code by e-mail), the account's computers, signing out,
//! deleting it with its reasons, and the questions it asks: the Terms, and which name stays when two accounts merge.
//!
//! - `AccountPane`: Settings > Account; `open_sheet`: its middle part as a sheet over the window.
//! - `account_menu`: the menu under you in the top bar.
//! - `sign_out`, `delete_data`, `ask_terms_once`: the questions, for the pane, the menu and the app.
//!
//! Who you are signed in as is `mine::Mine::account`, the one of the program.

mod flow;
mod leave;
mod menu;
mod terms;

pub use flow::{set_sync, github};
pub(crate) use flow::{to_ask, ask_pending};
pub use leave::{sign_out, delete_data};
pub use menu::{MenuEvent, MenuOptions, AccountMenu, account_menu};
pub(crate) use menu::{menu_open, menu_just_shut, on_menu};
pub use terms::{ask_terms_once};
use flow::*;
use leave::*;
use terms::*;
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
use orbiterm_ui::person;
use orbiterm_ui_messages::store::Messages;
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

// ---------------------------------------------------------------------------------------------------------------------
// Signing in: it goes on while Settings is closed

impl Flow {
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

// ---------------------------------------------------------------------------------------------------------------------
// Deleting the account (or a guest's data)

impl Leave {
}

// ---------------------------------------------------------------------------------------------------------------------
// Merging: which name stays

impl Merge {
}

// ---------------------------------------------------------------------------------------------------------------------
// The Terms of Use

impl Terms {
}

// ---------------------------------------------------------------------------------------------------------------------
// The menu under you in the top bar

impl AccountMenu {
}

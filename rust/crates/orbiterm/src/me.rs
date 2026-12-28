//! Your account as the server has it: read when the line is there and whenever it says something of it changed. Your picture,
//! the account menu, the Terms and the settings that follow the account hang on it.

use crate::ui::online::{self, Online, OnlineEvent};
use crate::ui::layer;
use crate::sync;
use crate::window::quietly;
use gpui::*;
use orbiterm_cloud::account::{self, AccountInfo};
use orbiterm_ui_profile::account::{MenuEvent, ask_terms_once, err_text};
use orbiterm_ui_settings as settings;
use std::time::Duration;

#[derive(Default)]
pub struct Me {
    pub account: Option<AccountInfo>,
    loading: bool,
    /// It changed again while it was being read.
    again: bool,
}

struct Global_(Entity<Me>);
impl Global for Global_ {}

pub fn global(cx: &mut App) -> Entity<Me> {
    if let Some(g) = cx.try_global::<Global_>() {
        return g.0.clone();
    }
    let me = cx.new(|_| Me::default());
    cx.set_global(Global_(me.clone()));
    me
}

impl Me {
    fn load(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.loading, true) {
            self.again = true;
            return;
        }
        let ask = online::ask(cx, account::get);
        cx.spawn(async move |this, cx| {
            let got = ask.await;
            let failed = got.is_err();
            let _ = this.update(cx, |me, cx| {
                me.loading = false;
                if let Ok(account) = got {
                    me.take(Some(account), cx);
                }
                if std::mem::take(&mut me.again) {
                    me.load(cx);
                }
            });
            if failed {
                // The next news of the line asks again; this is for a server that was only busy.
                cx.background_executor().timer(Duration::from_secs(60)).await;
                let _ = this.update(cx, |me, cx| {
                    if me.account.is_none() && registered(cx) {
                        me.load(cx);
                    }
                });
            }
        })
        .detach();
    }

    fn take(&mut self, account: Option<AccountInfo>, cx: &mut Context<Self>) {
        self.account = account;
        sync::follow(self.account.as_ref(), cx);
        cx.notify();
        if let Some(account) = self.account.clone() {
            quietly(cx, move |window, cx| {
                if !layer::has_sheet(window, cx) && !crate::start::welcoming(cx) {
                    ask_terms_once(&account, window, cx);
                }
            });
        }
    }

    fn device(&self) -> Option<String> {
        Some(self.account.as_ref()?.devices.iter().find(|d| d.current)?.id.clone())
    }
}

fn registered(cx: &App) -> bool {
    Online::global(cx).is_some_and(|o| o.read(cx).state.registered == Some(true))
}

pub fn init(cx: &mut App) {
    let me = global(cx);
    let Some(line) = Online::global(cx) else { return };
    sync::init(cx);
    let look = |me: &Entity<Me>, cx: &mut App| {
        let known = registered(cx);
        me.update(cx, |me, cx| match (known, me.account.is_some()) {
            (true, false) => me.load(cx),
            (false, true) => me.take(None, cx),
            _ => {}
        });
    };
    look(&me, cx);
    cx.subscribe(&line, move |_, event: &OnlineEvent, cx| match event {
        OnlineEvent::State => look(&me, cx),
        OnlineEvent::Live(event) => match event["type"].as_str() {
            // `hello` also comes after the line was lost: the account is read first, then its settings.
            Some(kind @ ("account" | "hello")) => {
                if registered(cx) {
                    me.update(cx, |me, cx| me.load(cx));
                }
                if kind == "hello" {
                    sync::resync(cx);
                }
            }
            Some("settings") => sync::event(event, me.read(cx).device(), cx),
            _ => {}
        },
        _ => {}
    })
    .detach();
}

/// Picked in the account menu.
pub fn chosen(event: &MenuEvent, window: &mut Window, cx: &mut App) {
    match event {
        MenuEvent::Settings | MenuEvent::Email => settings::open_settings(Some("account"), window, cx),
        MenuEvent::Sync(on) => {
            let account = global(cx).read(cx).account.clone();
            sync::enable(*on, account.as_ref(), cx);
        }
        MenuEvent::Github => {
            let ask = online::ask(cx, account::github_start);
            cx.spawn(async move |cx| {
                let got = ask.await;
                cx.update(|cx| match got {
                    // The browser does the rest; the line tells when it is done.
                    Ok(url) if url.starts_with("https://github.com/login/oauth/authorize?") => cx.open_url(&url),
                    Ok(_) => {}
                    Err(e) => layer::toast_error(err_text(&e.code), cx),
                });
            })
            .detach();
        }
        MenuEvent::Status(status) => {
            let status = status.clone();
            let ask = online::ask(cx, move |c| orbiterm_cloud::leaderboard::set_status(c, &status));
            cx.spawn(async move |cx| {
                let got = ask.await;
                cx.update(|cx| match got {
                    Ok(_) => {
                        if let Some(m) = orbiterm_ui_messages::store::Messages::global(cx) {
                            m.update(cx, |m, cx| m.load(cx));
                        }
                    }
                    Err(e) => layer::toast_error(err_text(&e.code), cx),
                });
            })
            .detach();
        }
    }
}

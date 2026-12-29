//! Settings > Claude: the Claude accounts, and what Claude may do with your chats (the MCP server and its connections).

use crate::accounts_pop::{self, badge};
use crate::kit::{self, Look, sans, u};
use crate::page::SettingsPage;
use crate::{Changed, host};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEvent, InputState};
use orbiterm_base::{prefs, t, tp};
use orbiterm_model::accounts::{ClaudeAccounts, HUES};
use orbiterm_notes::mcp::{self, connect};
use orbiterm_ui::menu::{self, Menu};
use orbiterm_ui::{ask, c, ca, one_line, shape};
use serde_json::Value;
use std::collections::HashMap;
use std::time::Duration;

pub const MACHINE: &str = if cfg!(target_os = "macos") { "Mac" } else { "PC" };

/// How long a sign-in in the browser is waited for: asked this often, this many times.
const LOOK_EVERY: Duration = Duration::from_secs(5);
const LOOKS: usize = 60;
const NAME_LENGTH: usize = 24;

#[derive(Default, Clone, Copy)]
struct Connections {
    desktop_found: bool,
    desktop: bool,
    code: bool,
}

struct Rename {
    id: String,
    input: Entity<InputState>,
    _sub: Subscription,
}

pub struct State {
    /// `ClaudeAccounts::web_json`, read in the background.
    list: Value,
    connections: Connections,
    form: bool,
    name: Entity<InputState>,
    hue: &'static str,
    rename: Option<Rename>,
    menu: Option<(Entity<Menu>, Subscription)>,
    /// What went wrong with the accounts, and with a connection.
    pub error: Option<String>,
    mcp_error: Option<String>,
    /// An account is being made, a connection is being made: a second click doesn't do it again.
    busy: bool,
    connecting: bool,
    _sub: Subscription,
}

fn name_input(value: String, window: &mut Window, cx: &mut Context<SettingsPage>) -> Entity<InputState> {
    cx.new(|cx| InputState::new(window, cx).default_value(value).validate(|s, _| s.chars().count() <= NAME_LENGTH))
}

impl State {
    pub fn new(window: &mut Window, cx: &mut Context<SettingsPage>) -> Self {
        let name = name_input(String::new(), window, cx);
        let sub = cx.subscribe_in(&name, window, |p, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                p.add_account(window, cx);
            }
        });
        State {
            list: Value::Null,
            connections: Connections::default(),
            form: false,
            name,
            hue: HUES[0],
            rename: None,
            menu: None,
            error: None,
            mcp_error: None,
            busy: false,
            connecting: false,
            _sub: sub,
        }
    }

    fn accounts(&self) -> &[Value] {
        self.list["accounts"].as_array().map_or(&[], Vec::as_slice)
    }
}

/// The sign-ins waited for, whatever screen is open; taking one out stops the wait.
#[derive(Default)]
struct SignIns(HashMap<String, Task<()>>);
impl Global for SignIns {}

fn stop_waiting(id: &str, cx: &mut App) {
    cx.default_global::<SignIns>().0.remove(id);
}

/// A terminal with Claude's own sign-in for this account, and the wait until Claude knows who it is. Asked again, it starts over.
fn sign_in(id: String, window: &mut Window, cx: &mut App) {
    host(cx).sign_in(&id, window, cx);
    let names = server_names(cx);
    let of = id.clone();
    let wait = cx.spawn(async move |cx| {
        for _ in 0..LOOKS {
            cx.background_executor().timer(LOOK_EVERY).await;
            let (id, names) = (of.clone(), names.clone());
            let signed_in = cx
                .background_executor()
                .spawn(async move {
                    let names: Vec<&str> = names.iter().map(String::as_str).collect();
                    ClaudeAccounts::refresh_status(&id, &names) && ClaudeAccounts::account(Some(&id)).is_none_or(|a| !a.email.is_empty())
                })
                .await;
            if signed_in {
                break;
            }
        }
        cx.update(|cx| {
            stop_waiting(&of, cx);
            crate::changed(Changed::Pref("claudeAccounts"), cx);
        });
    });
    cx.default_global::<SignIns>().0.insert(id, wait);
}

/// The names the notes server and the chats' server have in the AIs' settings: a new account gets them too.
fn server_names(cx: &App) -> Vec<String> {
    host(cx).mcp().map(|c| vec![c.server_name(), c.notes_name()]).unwrap_or_default()
}

/// Windows: without Claude Code there is no sign-in, and no account to leave behind. The Mac's login shell finds it by itself.
fn no_claude() -> Option<String> {
    (cfg!(windows) && orbiterm_model::launch::claude_program().is_none()).then(|| t("claudeAccounts.err.noCli"))
}

fn mode() -> &'static str {
    match prefs::string("mcpMode").as_deref() {
        Some("watch") => "watch",
        Some("write") => "write",
        _ => "off",
    }
}

fn apply_mode(mode: &'static str, cx: &mut App) {
    prefs::set("mcpMode", mode);
    mcp::SHARED.set_mode(mode);
    crate::changed(Changed::Pref("mcpMode"), cx);
}

/// Less goes at once; Claude seeing or doing more asks first, with Cancel on Return.
fn set_mode(to: &'static str, window: &mut Window, cx: &mut App) {
    let rank = |m: &str| ["off", "watch", "write"].iter().position(|x| *x == m);
    if rank(to) <= rank(mode()) {
        if to != mode() {
            apply_mode(to, cx);
        }
        return;
    }
    let body = t(&format!("system.mcp.ask.{to}.body.{}", if cfg!(target_os = "macos") { "mac" } else { "win" }));
    let yes = t(if to == "write" { "system.mcp.ask.allowTyping" } else { "system.mcp.ask.allow" });
    ask::ask(t(&format!("system.mcp.ask.{to}.title")), body, vec![(t("common.cancel"), ask::Kind::Plain), (yes, ask::Kind::Plain)], window, cx, move |answer, _, cx| {
        if answer == Some(1) {
            apply_mode(to, cx);
        }
    });
}

/// The other ways to the server.
#[derive(Clone, Copy)]
enum Way {
    Desktop(bool),
    Code,
    Extension,
}

impl SettingsPage {
    pub(crate) fn read_accounts(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let list = cx.background_executor().spawn(async { ClaudeAccounts::web_json() }).await;
            let _ = this.update(cx, |p, cx| {
                if p.acct.list != list {
                    p.acct.list = list;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn read_connections(&mut self, cx: &mut Context<Self>) {
        let Some(config) = host(cx).mcp() else { return };
        cx.spawn(async move |this, cx| {
            let now = cx.background_executor().spawn(async move { Connections { desktop_found: connect::desktop_found(), desktop: connect::desktop_connected(&config), code: connect::code_connected(&config) } }).await;
            let _ = this.update(cx, |p, cx| {
                p.acct.connections = now;
                cx.notify();
            });
        })
        .detach();
    }

    /// The form for one more account, with a colour no other has.
    pub(crate) fn open_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let taken = |hue: &str| self.acct.accounts().iter().any(|a| a["hue"].as_str() == Some(hue));
        self.acct.hue = HUES.into_iter().find(|h| !taken(h)).unwrap_or(HUES[0]);
        // With a "work" one there already the second is probably the personal one.
        let work = t("accounts.new.workName").to_lowercase();
        let has_work = self.acct.accounts().iter().any(|a| a["label"].as_str().is_some_and(|l| l.eq_ignore_ascii_case("work") || l.to_lowercase() == work));
        let name = if has_work { t("accounts.new.defaultName") } else { String::new() };
        self.acct.form = true;
        self.acct.error = None;
        self.acct.name.update(cx, |s, cx| {
            s.set_value(name, window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    fn add_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let label = self.acct.name.read(cx).value().trim().to_owned();
        if label.is_empty() {
            self.acct.error = Some(t("accounts.err.noName"));
            cx.notify();
            return;
        }
        if std::mem::replace(&mut self.acct.busy, true) {
            return;
        }
        self.acct.form = false;
        self.acct.error = None;
        cx.notify();
        let (hue, names) = (self.acct.hue, server_names(cx));
        cx.spawn_in(window, async move |this, cx| {
            let made = cx
                .background_executor()
                .spawn(async move {
                    if let Some(e) = no_claude() {
                        return Err(e);
                    }
                    let names: Vec<&str> = names.iter().map(String::as_str).collect();
                    ClaudeAccounts::create(&label, Some(hue), &names).ok_or_else(|| t("claudeAccounts.err.needName"))
                })
                .await;
            let _ = this.update_in(cx, |p, window, cx| {
                p.acct.busy = false;
                match made {
                    Ok(a) => sign_in(a.id, window, cx),
                    Err(e) => p.acct.error = Some(e),
                }
                crate::changed(Changed::Pref("claudeAccounts"), cx);
            });
        })
        .detach();
    }

    fn sign_in_again(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.acct.error = no_claude();
        if self.acct.error.is_none() {
            sign_in(id, window, cx);
        }
        cx.notify();
    }

    /// Rename, the four colours, and taking it out (never Claude Code's own account).
    fn account_menu(&mut self, a: &Value, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let id = a["id"].as_str().unwrap_or_default().to_owned();
        let label = a["label"].as_str().unwrap_or_default().to_owned();
        let this = cx.weak_entity();
        let mut items = vec![{
            let (this, id, label) = (this.clone(), id.clone(), label.clone());
            menu::Item::new(t("accounts.menu.rename"), move |window, cx| {
                let _ = this.update(cx, |p, cx| p.start_rename(id.clone(), label.clone(), window, cx));
            })
        }];
        items.push(menu::Item::Separator);
        for (n, hue) in HUES.into_iter().enumerate() {
            let id = id.clone();
            let name = tp("accounts.colour.n", &[("n", &(n + 1).to_string())]);
            items.push(menu::Item::choice(name, "", a["hue"].as_str() == Some(hue), move |_, cx| {
                ClaudeAccounts::update(&id, |a| a.hue = hue.to_owned());
                crate::changed(Changed::Pref("claudeAccounts"), cx);
            }));
        }
        if a["isDefault"].as_bool() != Some(true) {
            items.push(menu::Item::Separator);
            items.push(menu::Item::danger(t("accounts.menu.remove"), move |window, cx| {
                let (this, id) = (this.clone(), id.clone());
                let text = t(if cfg!(target_os = "macos") { "accounts.remove.text.mac" } else { "accounts.remove.text.win" });
                ask::confirm(tp("accounts.remove.title", &[("name", &label)]), text, t("accounts.remove.ok"), window, cx, move |_, cx| {
                    let error = if host(cx).chats_running(&id, cx) > 0 {
                        Some(t("claudeAccounts.err.chatRunning"))
                    } else {
                        stop_waiting(&id, cx);
                        ClaudeAccounts::remove(&id)
                    };
                    let _ = this.update(cx, |p, _| p.acct.error = error);
                    crate::changed(Changed::Pref("claudeAccounts"), cx);
                });
            }));
        }
        let menu = Menu::open(items, at, window, cx);
        let gone = cx.subscribe(&menu, |p, _, _: &DismissEvent, cx| {
            p.acct.menu = None;
            cx.notify();
        });
        self.acct.menu = Some((menu, gone));
        cx.notify();
    }

    fn start_rename(&mut self, id: String, label: String, window: &mut Window, cx: &mut Context<Self>) {
        let input = name_input(label, window, cx);
        input.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        let sub = cx.subscribe(&input, |p, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                p.end_rename(true, cx);
            }
        });
        self.acct.rename = Some(Rename { id, input, _sub: sub });
        cx.notify();
    }

    /// Esc while a name is changed leaves it as it was.
    pub(crate) fn renaming(&self) -> bool {
        self.acct.rename.is_some()
    }

    pub(crate) fn end_rename(&mut self, keep: bool, cx: &mut Context<Self>) {
        let Some(r) = self.acct.rename.take() else { return };
        if keep {
            ClaudeAccounts::rename(&r.id, &r.input.read(cx).value());
            crate::changed(Changed::Pref("claudeAccounts"), cx);
        }
        cx.notify();
    }

    fn account_row(&self, a: &Value, several: bool, cx: &mut Context<Self>) -> Div {
        let id = a["id"].as_str().unwrap_or_default().to_owned();
        let name = a["label"].as_str().unwrap_or_default().to_owned();
        let row = div().flex().items_center().gap(u(12.0)).min_h(u(52.0)).py(u(10.0)).child(badge(a, 28.0));
        let button = |key: &str, text: &str| (SharedString::from(format!("{key}-{id}")), t(text));

        if let Some(r) = self.acct.rename.as_ref().filter(|r| r.id == id) {
            let (save, cancel) = (button("save", "accounts.save"), button("keep", "accounts.cancel"));
            return row
                .child(div().flex_1().min_w_0().child(text_box(&r.input, t("accounts.rename.aria"))))
                .child(kit::button(save.0, save.1, Look::Plain, true, cx.listener(|p, _, _, cx| p.end_rename(true, cx))))
                .child(kit::button(cancel.0, cancel.1, Look::Plain, true, cx.listener(|p, _, _, cx| p.end_rename(false, cx))));
        }
        if cx.try_global::<SignIns>().is_some_and(|s| s.0.contains_key(&id)) {
            let cancel = button("cancel", "accounts.cancel");
            return row
                .child(
                    kit::label(name, "").child(div().text_color(c("amber")).text_size(u(12.5)).child(t("accounts.signingIn"))),
                )
                .child(kit::button(cancel.0, cancel.1, Look::Plain, true, move |_, _, cx| {
                    stop_waiting(&id, cx);
                    crate::redraw(cx);
                }));
        }
        let text = |key: &str| a[key].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
        let mut sub = [text("email"), text("plan"), text("orgName")].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ");
        if sub.is_empty() {
            sub = t(if a["isDefault"].as_bool() == Some(true) { "accounts.own" } else { "accounts.notSignedIn" });
        }
        let title = div().flex().items_center().gap(u(6.0)).child(one_line(name.clone())).when(several && accounts_pop::is_usual(a, self.acct.accounts()), |d| d.child(kit::tag(t("accounts.default"))));
        let again = id.clone();
        let (again_id, again_text) = button("signin", "accounts.signIn");
        let of = a.clone();
        let more = kit::button(SharedString::from(format!("more-{id}")), "\u{2022}\u{2022}\u{2022}", Look::Plain, true, cx.listener(move |p, ev: &ClickEvent, window, cx| p.account_menu(&of, ev.position(), window, cx)))
            .w(u(28.0))
            .px_0()
            .aria_label(tp("accounts.more.aria", &[("name", &name)]));
        row.child(kit::label(title, sub).children(text("note").map(|n| div().text_color(c("amber")).text_size(u(12.5)).child(n))))
            .map(|d| {
                if a["signedIn"].as_bool() == Some(true) {
                    d.child(accounts_pop::limits_line(&a["limits"]))
                } else {
                    d.child(kit::button(again_id, again_text, Look::Plain, true, cx.listener(move |p, _, window, cx| p.sign_in_again(again.clone(), window, cx))))
                }
            })
            .child(more)
    }

    /// The form for one more account, on its own ground at the foot of the box.
    fn form(&self, cx: &mut Context<Self>) -> Div {
        let taken = |hue: &str| self.acct.accounts().iter().any(|a| a["hue"].as_str() == Some(hue));
        let (free, used): (Vec<_>, Vec<_>) = HUES.into_iter().enumerate().partition(|(_, h)| !taken(h));
        let colours = div().flex().flex_none().gap(u(10.0)).children(free.into_iter().chain(used).map(|(n, hue)| {
            let on = hue == self.acct.hue;
            div()
                .id(("hue", n))
                .size(u(26.0))
                .p(u(2.0))
                .rounded_full()
                .border_2()
                .border_color(if on { accounts_pop::hue_color(hue) } else { transparent_black() })
                .cursor(shape::pointer())
                .tab_index(0)
                .focus_visible(|s| s.border_color(c("hi")))
                .role(Role::RadioButton)
                .aria_label(tp("accounts.colour.n", &[("n", &(n + 1).to_string())]))
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .on_click(cx.listener(move |p, _, _, cx| {
                    p.acct.hue = hue;
                    cx.notify();
                }))
                .child(div().size_full().rounded_full().bg(accounts_pop::hue_color(hue)))
        }));
        div()
            .mx(u(-16.0))
            .px(u(16.0))
            .pt(u(14.0))
            .pb(u(16.0))
            .rounded_b(u(10.0))
            .bg(ca("accent", 0.06))
            .flex()
            .flex_col()
            .child(div().mb(u(4.0)).text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(t("accounts.new.title")))
            .child(div().mb(u(12.0)).max_w(u(544.0)).text_color(c("txt3")).text_size(u(12.5)).child(t("accounts.new.text")))
            .child(
                div()
                    .mb(u(12.0))
                    .flex()
                    .items_center()
                    .gap(u(10.0))
                    .text_color(c("txt2"))
                    .text_size(u(13.0))
                    .child(t("accounts.new.name"))
                    .child(div().w(u(224.0)).child(text_box(&self.acct.name, t("accounts.rename.aria"))))
                    .child(colours),
            )
            .child(
                div()
                    .flex()
                    .gap(u(8.0))
                    .child(kit::button("add-go", t("accounts.new.go"), Look::Main, !self.acct.busy, cx.listener(|p, _, window, cx| p.add_account(window, cx))))
                    .child(kit::button("add-cancel", t("accounts.cancel"), Look::Plain, true, cx.listener(|p, _, _, cx| {
                        p.acct.form = false;
                        p.acct.error = None;
                        cx.notify();
                    }))),
            )
            .children(self.acct.error.clone().map(error))
    }

    fn accounts_group(&self, cx: &mut Context<Self>) -> Div {
        let accounts = self.acct.accounts();
        let several = accounts.len() > 1;
        let mut rows: Vec<AnyElement> = accounts.iter().map(|a| self.account_row(a, several, cx).into_any_element()).collect();
        if self.acct.form {
            rows.push(self.form(cx).into_any_element());
        } else {
            rows.push(
                div()
                    .id("add-account")
                    .flex()
                    .flex_col()
                    .gap(u(3.0))
                    .py(u(10.0))
                    .cursor(shape::pointer())
                    .text_color(c("accent-soft"))
                    .hover(|s| s.text_color(c("hi")))
                    .tab_index(0)
                    .focus_visible(|s| s.text_color(c("hi")))
                    .role(Role::Button)
                    .on_click(cx.listener(|p, _, window, cx| p.open_form(window, cx)))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(format!("+ {}", t(if several { "accounts.add.btn.many" } else { "accounts.add.btn.one" }))))
                    .child(div().text_color(c("txt3")).text_size(u(12.0)).child(t("accounts.add.btn.sub")))
                    .into_any_element(),
            );
        }
        let last = accounts.iter().any(|a| a["forNew"].as_bool() == Some(true));
        kit::group(t("accounts.group.title"), rows)
            .children(self.acct.error.clone().filter(|_| !self.acct.form).map(error))
            .child(kit::note(t(if last { "accounts.group.note.last" } else { "accounts.group.note" })))
            .children(self.acct.menu.as_ref().map(|(m, _)| m.clone()))
    }

    /// Connects or disconnects one of the ways to the server, in the background; what went wrong stands under the box.
    fn connect(&mut self, way: Way, cx: &mut Context<Self>) {
        let Some(config) = host(cx).mcp() else { return };
        if std::mem::replace(&mut self.acct.connecting, true) {
            return;
        }
        self.acct.mcp_error = None;
        cx.notify();
        let version = host(cx).app_version();
        let (tx, rx) = async_channel::bounded(1);
        match way {
            Way::Code => connect::connect_code(&config, move |ok| {
                let _ = tx.send_blocking(if ok { Ok(None) } else { Err("code_refused") });
            }),
            _ => cx
                .background_spawn(async move {
                    let done = match way {
                        Way::Desktop(true) => connect::connect_desktop(&config).map_or(Ok(None), Err),
                        Way::Extension => connect::install_extension(&config, &version).map(Some),
                        _ => {
                            connect::disconnect_desktop(&config);
                            Ok(None)
                        }
                    };
                    let _ = tx.send(done).await;
                })
                .detach(),
        }
        cx.spawn(async move |this, cx| {
            let done = rx.recv().await.unwrap_or(Err("closed"));
            let _ = this.update(cx, |p, cx| {
                p.acct.connecting = false;
                match done {
                    // Claude itself asks before it takes the extension in.
                    Ok(Some(file)) => cx.open_with_system(&file),
                    Ok(None) => {}
                    Err(why) => {
                        tracing::warn!("the connection to Claude: {why}");
                        // The words today's app gives for each reason.
                        p.acct.mcp_error = Some(match why {
                            "desktop_missing" => tp("settings.mcp.noDesktop", &[("machine", MACHINE)]),
                            "desktop_unreadable" => t("settings.mcp.err.desktopUnreadable"),
                            "desktop_write" => t("settings.mcp.err.desktopWrite"),
                            "code_refused" => t("settings.mcp.err.code"),
                            "extension_prepare" => t("settings.mcp.err.extPrepare"),
                            "extension_pack" => t("settings.mcp.err.extPack"),
                            _ => t("settings.toast.failed"),
                        });
                    }
                }
                p.read_connections(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn connect_group(&self, cx: &mut Context<Self>) -> Div {
        let now = self.acct.connections;
        let able = host(cx).mcp().is_some() && !self.acct.connecting;
        let win = cfg!(windows);
        let desktop_note = match (now.desktop, now.desktop_found) {
            (true, _) => t(if win { "settings.mcp.desktopOnWin" } else { "settings.mcp.desktopOn" }),
            (_, true) => t(if win { "settings.mcp.desktopAddWin" } else { "settings.mcp.desktopAdd" }),
            _ => tp("settings.mcp.noDesktop", &[("machine", MACHINE)]),
        };
        let desktop = kit::button("mcp-desktop", t(if now.desktop { "settings.mcp.remove" } else { "settings.mcp.connect" }), Look::Plain, able && (now.desktop || now.desktop_found), cx.listener(move |p, _, _, cx| p.connect(Way::Desktop(!now.desktop), cx)));
        let code = kit::button("mcp-code", t(if now.code { "settings.mcp.connected" } else { "settings.mcp.connect" }), Look::Plain, able && !now.code, cx.listener(|p, _, _, cx| p.connect(Way::Code, cx)));
        let extension = kit::button("mcp-ext", t("settings.mcp.ext.btn"), Look::Plain, able, cx.listener(|p, _, _, cx| p.connect(Way::Extension, cx)));
        kit::group(
            t("settings.g.connect"),
            vec![
                kit::line("Claude Desktop", desktop_note, desktop).into_any_element(),
                kit::line("Claude Code", t(if now.code { "settings.mcp.codeOn" } else { "settings.mcp.codeAdd" }), code).into_any_element(),
                kit::line(t("settings.mcp.ext"), t("settings.mcp.ext.hint"), extension).into_any_element(),
            ],
        )
        .children(self.acct.mcp_error.clone().map(error))
    }

    pub(crate) fn claude(&mut self, cx: &mut Context<Self>) -> Vec<(i32, AnyElement)> {
        let now = mode();
        let modes: Vec<(&'static str, SharedString)> = ["off", "watch", "write"].map(|m| (m, t(&format!("settings.mcp.{m}")).into())).to_vec();
        let choice = kit::segments("mcp-mode", Some(&now), &modes, true, |m, window, cx| set_mode(m, window, cx));
        let mut out = vec![
            (10, self.accounts_group(cx).into_any_element()),
            (20, kit::group(t("settings.g.mcp"), vec![kit::line(t("settings.mcp.use"), t(&format!("settings.mcp.note.{now}")), choice).into_any_element()]).into_any_element()),
        ];
        if now != "off" {
            out.push((30, self.connect_group(cx).into_any_element()));
        }
        let notes = kit::sentence("mcp-notes", &t("settings.mcp.notesNote"), &[("link", t("settings.notesAi"))], |_, window, cx| host(cx).open_notes_ai(window, cx));
        let sign = t(if cfg!(windows) { "settings.mcp.signTray" } else { "settings.mcp.signMenu" });
        out.push((
            40,
            div()
                .child(kit::note(notes))
                .child(kit::note(t("settings.mcp.note1")))
                .child(kit::note(tp("settings.mcp.note2", &[("sign", &sign)])))
                .into_any_element(),
        ));
        out
    }
}

fn error(text: String) -> Div {
    div().mt(u(8.0)).mx(u(2.0)).text_color(c("red-soft")).text_size(u(12.5)).child(text)
}

/// A name's field.
fn text_box(input: &Entity<InputState>, label: String) -> Stateful<Div> {
    div()
        .id("name-field")
        .aria_label(label)
        .flex()
        .items_center()
        .w_full()
        .h(u(28.0))
        .px(u(8.0))
        .rounded(u(6.0))
        .border_1()
        .border_color(ca("accent", 0.55))
        .bg(black().opacity(0.35))
        .text_color(c("hi"))
        .font_family(sans())
        .text_size(u(13.0))
        .child(div().flex_1().min_w_0().child(Input::new(input)))
}

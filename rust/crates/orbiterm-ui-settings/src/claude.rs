//! Settings > Claude: the Claude accounts, and what Claude may do with your chats (the notes server and its connections).

use crate::accounts_pop::{hue_color, limits_text};
use crate::page::SettingsPage;
use crate::{Changed, host, kit};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputState};
use orbiterm_base::{prefs, t, tp};
use orbiterm_model::accounts::{ClaudeAccounts, HUES};
use orbiterm_notes::mcp::connect;
use orbiterm_ui::controls::{Look, button, off, pill, segments};
use orbiterm_ui::menu::{self, Menu};
use orbiterm_ui::{ask, c, em, field, icon_button, layer, one_line};
use serde_json::Value;
use std::collections::HashSet;

pub const MACHINE: &str = if cfg!(target_os = "macos") { "Mac" } else { "PC" };

#[derive(Default, Clone, Copy)]
struct Mcp {
    desktop_found: bool,
    desktop_on: bool,
    code_on: bool,
}

pub struct State {
    list: Option<Value>,
    mcp: Mcp,
    adding: bool,
    name: Entity<InputState>,
    hue: usize,
    rename: Option<(String, Entity<InputState>, Subscription)>,
    menu: Option<(Entity<Menu>, Subscription)>,
    error: Option<String>,
    /// Accounts whose sign-in is waited for.
    signing: HashSet<String>,
    mcp_busy: bool,
}

impl State {
    pub fn new(window: &mut Window, cx: &mut Context<SettingsPage>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx));
        State { list: None, mcp: Mcp::default(), adding: false, name, hue: 0, rename: None, menu: None, error: None, signing: HashSet::new(), mcp_busy: false }
    }
}

fn names(cx: &App) -> Vec<String> {
    host(cx).mcp().map(|c| vec![c.server_name(), c.notes_name()]).unwrap_or_default()
}

fn mode() -> &'static str {
    match prefs::string("mcpMode").as_deref() {
        Some("watch") => "watch",
        Some("write") => "write",
        _ => "off",
    }
}

impl SettingsPage {
    pub(crate) fn read_accounts(&mut self, cx: &mut Context<Self>) {
        self.acct.list = Some(ClaudeAccounts::web_json());
        if let Some(config) = host(cx).mcp() {
            cx.spawn(async move |this, cx| {
                let info = cx
                    .background_executor()
                    .spawn(async move { Mcp { desktop_found: connect::desktop_found(), desktop_on: connect::desktop_connected(&config), code_on: connect::code_connected(&config) } })
                    .await;
                let _ = this.update(cx, |p, cx| {
                    p.acct.mcp = info;
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    pub(crate) fn claude_lead(&self) -> String {
        if self.acct.list.as_ref().is_some_and(|l| l["accounts"].as_array().is_some_and(|a| !a.is_empty())) {
            t("settings.claude.leadAccts")
        } else {
            tp("settings.claude.lead", &[("machine", MACHINE)])
        }
    }

    /// Waits for the sign-in of an account (its status says when Claude is signed in under it), then reads the list again.
    fn wait_for_sign_in(&mut self, id: String, cx: &mut Context<Self>) {
        if !self.acct.signing.insert(id.clone()) {
            return;
        }
        let names = names(cx);
        cx.spawn(async move |this, cx| {
            for _ in 0..100 {
                cx.background_executor().timer(std::time::Duration::from_secs(3)).await;
                let alive = this.update(cx, |p, _| p.acct.signing.contains(&id));
                if !alive.unwrap_or(false) {
                    return;
                }
                let (check, list) = (id.clone(), names.clone());
                let done = cx
                    .background_executor()
                    .spawn(async move {
                        let refs: Vec<&str> = list.iter().map(String::as_str).collect();
                        ClaudeAccounts::refresh_status(&check, &refs)
                    })
                    .await;
                if done {
                    break;
                }
            }
            let _ = this.update(cx, |p, cx| {
                p.acct.signing.remove(&id);
                p.read_accounts(cx);
            });
        })
        .detach();
    }

    fn add_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let label = self.acct.name.read(cx).value().to_string();
        if label.trim().is_empty() {
            self.acct.error = Some(t("accounts.err.noName"));
            cx.notify();
            return;
        }
        let names = names(cx);
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        match ClaudeAccounts::create(&label, Some(HUES[self.acct.hue % HUES.len()]), &refs) {
            Some(a) => {
                self.acct.adding = false;
                self.acct.error = None;
                host(cx).sign_in(&a.id, window, cx);
                self.wait_for_sign_in(a.id, cx);
                self.read_accounts(cx);
            }
            None => self.acct.error = Some(t("accounts.err.generic")),
        }
        cx.notify();
    }

    fn account_menu(&mut self, id: String, is_default: bool, label: String, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let mut items = Vec::new();
        {
            let (this, id) = (this.clone(), id.clone());
            items.push(menu::Item::new(t("accounts.menu.rename"), move |window, cx| {
                let _ = this.update(cx, |p, cx| p.start_rename(id.clone(), window, cx));
            }));
        }
        items.push(menu::Item::Separator);
        for (n, hue) in HUES.iter().enumerate() {
            let (this, id) = (this.clone(), id.clone());
            items.push(menu::Item::new(tp("accounts.colour.n", &[("n", &(n + 1).to_string())]), move |_, cx| {
                ClaudeAccounts::update(&id, |a| a.hue = (*hue).to_owned());
                let _ = this.update(cx, |p, cx| p.read_accounts(cx));
                crate::changed(Changed::Pref("claudeAccounts"), cx);
            }));
        }
        if !is_default {
            items.push(menu::Item::Separator);
            let this = this.clone();
            items.push(menu::Item::danger(t("accounts.menu.remove"), move |window, cx| {
                let (this, id) = (this.clone(), id.clone());
                if host(cx).chats_running(&id, cx) > 0 {
                    ask::say(label.clone(), t("claudeAccounts.err.chatRunning"), window, cx);
                    return;
                }
                let text = t(if cfg!(target_os = "macos") { "accounts.remove.text.mac" } else { "accounts.remove.text.win" });
                ask::confirm(tp("accounts.remove.title", &[("name", &label)]), text, t("accounts.remove.ok"), window, cx, move |_, cx| {
                    if let Some(e) = ClaudeAccounts::remove(&id) {
                        layer::toast_error(e, cx);
                    }
                    let _ = this.update(cx, |p, cx| p.read_accounts(cx));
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

    fn start_rename(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let label = ClaudeAccounts::account(Some(&id)).map(|a| a.label).unwrap_or_default();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(label));
        input.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        let sub = cx.subscribe_in(&input, window, |p, input, event: &gpui_base::input::InputEvent, _, cx| {
            if matches!(event, gpui_base::input::InputEvent::PressEnter { .. }) {
                p.finish_rename(Some(input.read(cx).value().to_string()), cx);
            }
        });
        self.acct.rename = Some((id, input, sub));
        cx.notify();
    }

    fn finish_rename(&mut self, name: Option<String>, cx: &mut Context<Self>) {
        if let Some((id, _, _)) = self.acct.rename.take()
            && let Some(name) = name
        {
            ClaudeAccounts::rename(&id, &name);
            crate::changed(Changed::Pref("claudeAccounts"), cx);
        }
        self.read_accounts(cx);
    }

    fn set_mode(&mut self, m: &str, window: &mut Window, cx: &mut Context<Self>) {
        if mode() == m {
            return;
        }
        let apply = |m: &'static str, cx: &mut App| {
            if m == "off" { prefs::remove("mcpMode") } else { prefs::set("mcpMode", m) }
            orbiterm_notes::mcp::SHARED.set_mode(m);
            crate::changed(Changed::Pref("mcpMode"), cx);
        };
        let target: &'static str = match m {
            "watch" => "watch",
            "write" => "write",
            _ => "off",
        };
        if target == "off" {
            apply("off", cx);
            return;
        }
        // Turning it on asks first, as the page does.
        let mac = if cfg!(target_os = "macos") { "mac" } else { "win" };
        let (title, body) = (t(&format!("system.mcp.ask.{target}.title")), t(&format!("system.mcp.ask.{target}.body.{mac}")));
        let yes = t(if target == "write" { "system.mcp.ask.allowTyping" } else { "system.mcp.ask.allow" });
        ask::ask(title, body, vec![(t("common.cancel"), ask::Kind::Plain), (yes, ask::Kind::Main)], window, cx, move |answer, _, cx| {
            if answer == Some(1) {
                apply(target, cx);
            }
        });
    }

    fn connect_desktop(&mut self, on: bool, cx: &mut Context<Self>) {
        let Some(config) = host(cx).mcp() else { return };
        if on {
            self.acct.error = connect::connect_desktop(&config).map(|_| t("settings.toast.failed"));
        } else {
            connect::disconnect_desktop(&config);
            self.acct.error = None;
        }
        self.read_accounts(cx);
    }

    fn connect_code(&mut self, cx: &mut Context<Self>) {
        let Some(config) = host(cx).mcp() else { return };
        if self.acct.mcp_busy {
            return;
        }
        self.acct.mcp_busy = true;
        let (tx, rx) = async_channel_pair();
        connect::connect_code(&config, move |ok| {
            let _ = tx.send_blocking(ok);
        });
        cx.spawn(async move |this, cx| {
            let ok = rx.recv().await.unwrap_or(false);
            let _ = this.update(cx, |p, cx| {
                p.acct.mcp_busy = false;
                p.acct.error = (!ok).then(|| t("settings.toast.failed"));
                p.read_accounts(cx);
            });
        })
        .detach();
    }

    fn install_extension(&mut self, cx: &mut Context<Self>) {
        let Some(config) = host(cx).mcp() else { return };
        let version = host(cx).app_version();
        cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move { connect::install_extension(&config, &version) }).await;
            let _ = this.update(cx, |p, cx| {
                match result {
                    Ok(file) => {
                        host(cx).open_url(&format!("file://{}", file.display()), cx);
                        p.acct.error = None;
                    }
                    Err(_) => p.acct.error = Some(t("settings.toast.failed")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn claude(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Vec<(i32, AnyElement)> {
        let mut out: Vec<(i32, AnyElement)> = Vec::new();
        let list = self.acct.list.clone().unwrap_or(Value::Null);
        let accounts = list["accounts"].as_array().cloned().unwrap_or_default();
        let multiple = list["multiple"].as_bool().unwrap_or(false);
        let this = cx.weak_entity();

        // The accounts.
        let mut rows: Vec<AnyElement> = Vec::new();
        for a in &accounts {
            let id = a["id"].as_str().unwrap_or_default().to_owned();
            let label = a["label"].as_str().unwrap_or_default().to_owned();
            let signed_in = a["signedIn"].as_bool().unwrap_or(false);
            let is_default = a["isDefault"].as_bool().unwrap_or(false);
            let sub: String = {
                let email = a["email"].as_str().unwrap_or_default();
                if email.is_empty() {
                    t(if is_default { "accounts.own" } else { "accounts.notSignedIn" })
                } else {
                    let plan = a["plan"].as_str().filter(|p| !p.is_empty()).map(|p| tp("accounts.plan", &[("plan", p)]));
                    let org = a["orgName"].as_str().filter(|o| !o.is_empty() && *o != email).map(str::to_owned);
                    [Some(email.to_owned()), plan, org].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ")
                }
            };
            let renaming = self.acct.rename.as_ref().filter(|(rid, _, _)| *rid == id).map(|(_, input, _)| input.clone());
            let signing = self.acct.signing.contains(&id);
            let right: AnyElement = if signed_in {
                div().flex_none().text_color(c("txt2")).child(limits_text(&a["limits"])).into_any_element()
            } else if signing {
                let (this, id) = (this.clone(), id.clone());
                div()
                    .flex()
                    .items_center()
                    .gap(em(0.8))
                    .child(div().text_color(c("amber")).child(t("accounts.signingIn")))
                    .child(button(SharedString::from(format!("cancel-{id}")), t("accounts.cancel"), Look::Quiet).on_click(move |_, _, cx| {
                        let _ = this.update(cx, |p, cx| {
                            p.acct.signing.remove(&id);
                            cx.notify();
                        });
                    }))
                    .into_any_element()
            } else {
                let id = id.clone();
                button(SharedString::from(format!("signin-{id}")), t("accounts.signIn"), Look::Plain)
                    .on_click(cx.listener(move |p, _, window, cx| {
                        host(cx).sign_in(&id, window, cx);
                        p.wait_for_sign_in(id.clone(), cx);
                    }))
                    .into_any_element()
            };
            let (menu_id, menu_label) = (id.clone(), label.clone());
            let dots = icon_button(SharedString::from(format!("more-{id}")), crate::icons::DOTS, tp("accounts.more.aria", &[("name", &label)])).on_click(cx.listener(
                move |p, ev: &ClickEvent, window, cx| {
                    let at = ev.position();
                    p.account_menu(menu_id.clone(), is_default, menu_label.clone(), at, window, cx);
                },
            ));
            let name: AnyElement = match renaming {
                Some(input) => div()
                    .flex()
                    .items_center()
                    .gap(em(0.6))
                    .child(div().w(em(14.0)).child(field(Input::new(&input))))
                    .child(button("rename-save", t("accounts.save"), Look::Main).on_click(cx.listener({
                        let input = input.clone();
                        move |p, _, _, cx| {
                            let v = input.read(cx).value().to_string();
                            p.finish_rename(Some(v), cx);
                        }
                    })))
                    .child(button("rename-cancel", t("accounts.cancel"), Look::Quiet).on_click(cx.listener(|p, _, _, cx| p.finish_rename(None, cx))))
                    .into_any_element(),
                None => div()
                    .flex()
                    .items_center()
                    .gap(em(0.6))
                    .child(div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(label.clone()))
                    .when(multiple && a["forNew"].as_bool().unwrap_or(false), |d| d.child(pill(t("accounts.default"), c("accent-soft"))))
                    .into_any_element(),
            };
            rows.push(
                div()
                    .flex()
                    .items_center()
                    .gap(em(1.0))
                    .min_h(em(4.1))
                    .py(em(0.5))
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(em(2.3))
                            .rounded_full()
                            .bg(hue_color(a["hue"].as_str().unwrap_or("255, 176, 87")))
                            .text_color(rgb(0x1a0d05))
                            .font_weight(FontWeight::BOLD)
                            .child(a["initial"].as_str().unwrap_or("?").to_owned()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(name)
                            .child(one_line(sub).text_color(c("txt3")).text_size(em(0.9)))
                            .when_some(a["note"].as_str().map(str::to_owned), |d, n| d.child(div().text_color(c("amber")).text_size(em(0.88)).child(n))),
                    )
                    .child(right)
                    .child(dots)
                    .into_any_element(),
            );
        }
        // Adding one.
        if self.acct.adding {
            let swatches = div().flex().items_center().gap(em(0.6)).children(HUES.iter().enumerate().map(|(i, hue)| {
                let on = i == self.acct.hue;
                div()
                    .id(("hue", i))
                    .size(em(1.7))
                    .rounded_full()
                    .cursor_pointer()
                    .bg(hue_color(hue))
                    .border_2()
                    .border_color(if on { c("hi") } else { transparent_black() })
                    .aria_label(tp("accounts.colour.n", &[("n", &(i + 1).to_string())]))
                    .on_click(cx.listener(move |p, _, _, cx| {
                        p.acct.hue = i;
                        cx.notify();
                    }))
            }));
            rows.push(
                div()
                    .py(em(1.0))
                    .flex()
                    .flex_col()
                    .gap(em(0.7))
                    .child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).child(t("accounts.new.title")))
                    .child(div().text_color(c("txt3")).child(t("accounts.new.text")))
                    .child(div().text_color(c("txt3")).child(t("accounts.new.name")))
                    .child(field(Input::new(&self.acct.name)))
                    .child(swatches)
                    .when_some(self.acct.error.clone(), |d, e| d.child(div().text_color(c("red")).child(e)))
                    .child(
                        div()
                            .flex()
                            .gap(em(0.6))
                            .child(button("add-go", t("accounts.new.go"), Look::Main).on_click(cx.listener(|p, _, window, cx| p.add_account(window, cx))))
                            .child(button("add-cancel", t("accounts.cancel"), Look::Quiet).on_click(cx.listener(|p, _, _, cx| {
                                p.acct.adding = false;
                                p.acct.error = None;
                                cx.notify();
                            }))),
                    )
                    .into_any_element(),
            );
        } else {
            let first_name = if accounts.len() <= 1 { t("accounts.new.defaultName") } else { t("accounts.new.workName") };
            rows.push(
                kit::line(
                    t(if accounts.len() > 1 { "accounts.add.btn.many" } else { "accounts.add.btn.one" }),
                    t("accounts.add.btn.sub"),
                    button("add-account", "+", Look::Plain).aria_label(t("accounts.add.more")).on_click(cx.listener(move |p, _, window, cx| {
                        p.acct.adding = true;
                        p.acct.hue = 0;
                        p.acct.name.update(cx, |s, cx| {
                            s.set_value(first_name.clone(), window, cx);
                            s.focus(window, cx);
                        });
                        cx.notify();
                    })),
                )
                .into_any_element(),
            );
        }
        if !accounts.is_empty() || self.acct.adding {
            rows.push(kit::note(t(if accounts.len() > 1 { "accounts.group.note.last" } else { "accounts.group.note" })).into_any_element());
            out.push((
                10,
                kit::group(t("accounts.group.title"), rows).children(self.acct.menu.as_ref().map(|(m, _)| m.clone())).into_any_element(),
            ));
        } else {
            out.push((10, kit::group(t("accounts.group.title"), rows).into_any_element()));
        }

        // What Claude may do with the chats.
        let m = mode();
        let modes: Vec<(&'static str, SharedString)> = ["off", "watch", "write"].into_iter().map(|k| (k, t(&format!("settings.mcp.{k}")).into())).collect();
        let mut rows: Vec<AnyElement> = vec![
            kit::line(
                t("settings.mcp.use"),
                t(&format!("settings.mcp.note.{m}")),
                segments("mcp-mode", &m, &modes, {
                    let me = cx.weak_entity();
                    move |k, window, cx| {
                        let k = *k;
                        let _ = me.update(cx, |p, cx| p.set_mode(k, window, cx));
                    }
                }),
            )
            .into_any_element(),
        ];
        let _ = &mut rows;
        out.push((20, kit::group(t("settings.g.mcp"), rows).into_any_element()));
        if m != "off" {
            out.push((30, self.connect_group(cx).into_any_element()));
        }
        out
    }

    fn connect_group(&mut self, cx: &mut Context<Self>) -> Div {
        let mcp = self.acct.mcp;
        let has_server = host(cx).mcp().is_some();
        let win = cfg!(windows);
        let desktop_note = if !mcp.desktop_found {
            tp("settings.mcp.noDesktop", &[("machine", MACHINE)])
        } else if mcp.desktop_on {
            t(if win { "settings.mcp.desktopOnWin" } else { "settings.mcp.desktopOn" })
        } else {
            t(if win { "settings.mcp.desktopAddWin" } else { "settings.mcp.desktopAdd" })
        };
        let desktop_btn = {
            let on = mcp.desktop_on;
            let b = button("desktop", t(if on { "settings.mcp.remove" } else { "settings.mcp.connect" }), if on { Look::Quiet } else { Look::Plain });
            if !has_server || (!mcp.desktop_found && !on) { off(b) } else { b.on_click(cx.listener(move |p, _, _, cx| p.connect_desktop(!on, cx))) }
        };
        let code_btn = if mcp.code_on {
            div().text_color(c("green")).child(t("settings.mcp.connected")).into_any_element()
        } else {
            let b = button("code", t("settings.mcp.connect"), Look::Plain);
            if !has_server || self.acct.mcp_busy { off(b).into_any_element() } else { b.on_click(cx.listener(|p, _, _, cx| p.connect_code(cx))).into_any_element() }
        };
        let ext = {
            let b = button("ext", t("settings.mcp.ext.btn"), Look::Plain);
            if has_server { b.on_click(cx.listener(|p, _, _, cx| p.install_extension(cx))) } else { off(b) }
        };
        let sign = t(if cfg!(windows) { "settings.mcp.signTray" } else { "settings.mcp.signMenu" });
        let notes = div()
            .py(em(0.7))
            .flex()
            .flex_col()
            .gap(em(0.5))
            .text_color(c("txt3"))
            .text_size(em(0.9))
            .child(div().flex().flex_wrap().gap(em(0.3)).child(t("settings.mcp.notesNote").split("{link}").next().unwrap_or_default().to_owned()).child(
                kit::link("notes-ai-link", t("settings.notesAi")).on_click(cx.listener(|p, _, _, cx| p.show("privacy", cx))),
            ))
            .child(t("settings.mcp.note1"))
            .child(tp("settings.mcp.note2", &[("sign", &sign)]));
        kit::group(
            t("settings.g.connect"),
            vec![
                kit::line("Claude Desktop", desktop_note, desktop_btn).into_any_element(),
                kit::line("Claude Code", t(if mcp.code_on { "settings.mcp.codeOn" } else { "settings.mcp.codeAdd" }), code_btn).into_any_element(),
                kit::line(t("settings.mcp.ext"), t("settings.mcp.ext.hint"), ext).into_any_element(),
                div().when_some(self.acct.error.clone(), |d, e| d.py(em(0.6)).text_color(c("red")).child(e)).into_any_element(),
                notes.into_any_element(),
            ],
        )
    }
}

fn async_channel_pair() -> (async_channel::Sender<bool>, async_channel::Receiver<bool>) {
    async_channel::bounded(1)
}

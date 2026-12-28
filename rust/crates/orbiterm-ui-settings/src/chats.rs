//! Settings > Chats: the sound, the worktree reminder, the token savers, and the archived and deleted chats.

use crate::page::SettingsPage;
use crate::{Changed, archive, host, kit, savers};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{prefs, t, tp};
use orbiterm_ui::controls::{Look, button, pill, switch};
use orbiterm_ui::{c, em, fmt};
use orbiterm_usage::savers::Kind;
use serde_json::Value;
use std::collections::HashSet;

#[derive(Default)]
pub struct State {
    /// What `Savers::state` said last.
    state: Option<Value>,
    /// The savers being switched now.
    busy: HashSet<&'static str>,
}

impl SettingsPage {
    pub(crate) fn read_savers(&mut self, cx: &mut Context<Self>) {
        let savers = savers(cx);
        cx.spawn(async move |this, cx| {
            let state = cx.background_executor().spawn(async move { savers.state() }).await;
            let _ = this.update(cx, |p, cx| {
                p.saver.state = Some(state);
                cx.notify();
            });
        })
        .detach();
    }

    fn set_saver(&mut self, kind: Kind, on: bool, cx: &mut Context<Self>) {
        let which = kind.name();
        if !self.saver.busy.insert(which) {
            return;
        }
        let savers = savers(cx);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let done = cx.background_executor().spawn(async move { savers.set(kind, on) }).await;
            let _ = this.update(cx, |p, cx| {
                p.saver.busy.remove(which);
                if !done {
                    orbiterm_ui::layer::toast_error(t("settings.toast.failed"), cx);
                }
                p.read_savers(cx);
                crate::changed(Changed::Pref("tokenSavers"), cx);
            });
        })
        .detach();
    }

    /// What a saver says under its name.
    fn saver_note(&self, kind: Kind) -> String {
        let which = kind.name();
        if self.saver.busy.contains(which) {
            let on = self.saver.state.as_ref().and_then(|s| s[which]["on"].as_bool()).unwrap_or(false);
            return t(if on { "cloud.saver.turningOff" } else { "cloud.saver.turningOn" });
        }
        let Some(s) = self.saver.state.as_ref().map(|s| &s[which]) else { return String::new() };
        let on = s["on"].as_bool().unwrap_or(false);
        if !on && !s["available"].as_bool().unwrap_or(false) {
            return t("cloud.saver.unavailable");
        }
        if on && let Some(saved) = s["saved"].as_f64() {
            let pct = s["pct"].as_f64().unwrap_or(0.0).round();
            let commands = s["commands"].as_i64().unwrap_or(0);
            return tp("cloud.saver.saved", &[("saved", &fmt::tokens(saved)), ("pct", &format!("{pct:.0}")), ("commands", &commands.to_string())]);
        }
        t(&format!("cloud.saver.{}.{which}", if on { "on" } else { "off" }))
    }

    pub(crate) fn chats(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Vec<(i32, AnyElement)> {
        let mut out: Vec<(i32, AnyElement)> = Vec::new();
        let sound = prefs::bool("soundOn", false);
        out.push((
            10,
            kit::group(
                t("settings.g.sound"),
                vec![
                    kit::line(
                        t("settings.sound"),
                        t("settings.sound.hint"),
                        switch("sound", sound, t("settings.sound.tip"), |on, _, cx| {
                            prefs::set("soundOn", on);
                            if on {
                                host(cx).play_sample(cx);
                            }
                            crate::changed(Changed::Pref("soundOn"), cx);
                        }),
                    )
                    .into_any_element(),
                ],
            )
            .into_any_element(),
        ));
        if cfg!(target_os = "macos") {
            let on = prefs::bool("worktreeNudge", true);
            out.push((
                20,
                kit::group(
                    t("settings.g.worktrees"),
                    vec![
                        kit::line(
                            t("settings.worktree"),
                            t("settings.worktree.hint"),
                            switch("worktree", on, t("settings.worktree.tip"), |on, _, cx| {
                                prefs::set("worktreeNudge", on);
                                crate::changed(Changed::Pref("worktreeNudge"), cx);
                            }),
                        )
                        .into_any_element(),
                    ],
                )
                .into_any_element(),
            ));
        }
        let rows: Vec<AnyElement> = Kind::ALL
            .into_iter()
            .map(|kind| {
                let which = kind.name();
                let s = self.saver.state.as_ref().map(|s| &s[which]);
                let on = s.and_then(|s| s["on"].as_bool()).unwrap_or(false);
                let usable = on || s.is_none_or(|s| s["available"].as_bool().unwrap_or(false));
                let busy = self.saver.busy.contains(which);
                let this = cx.weak_entity();
                let mut sw = switch(SharedString::from(format!("saver-{which}")), on, tp("cloud.saver.turn", &[("which", which)]), move |on, _, cx| {
                    let _ = this.update(cx, |p, cx| p.set_saver(kind, on, cx));
                });
                if !usable || busy {
                    sw = sw.opacity(0.4).cursor_not_allowed();
                }
                let title = div().flex().items_center().gap(em(0.6)).child(t(&format!("settings.saver.{which}"))).child(pill(which, c("txt3")));
                let _ = title;
                kit::line(t(&format!("settings.saver.{which}")), self.saver_note(kind), div().flex().items_center().gap(em(0.8)).child(pill(which, c("txt3"))).child(sw)).into_any_element()
            })
            .collect();
        out.push((30, kit::group(t("settings.g.savers"), rows).into_any_element()));
        out.push((
            40,
            kit::group(
                t("settings.g.archived"),
                vec![
                    kit::line(
                        t("settings.archived"),
                        t("settings.archived.hint"),
                        button("show-archived", t("settings.show"), Look::Plain).on_click(|_, window, cx| archive::open(archive::Tab::Archived, window, cx)),
                    )
                    .into_any_element(),
                    kit::line(
                        t("settings.deleted"),
                        t("settings.deleted.hint"),
                        button("show-deleted", t("settings.show"), Look::Plain).on_click(|_, window, cx| archive::open(archive::Tab::Deleted, window, cx)),
                    )
                    .into_any_element(),
                ],
            )
            .into_any_element(),
        ));
        out
    }
}

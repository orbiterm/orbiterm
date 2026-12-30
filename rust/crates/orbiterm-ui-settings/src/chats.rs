//! Settings > Chats: the sound, the notice of a chat that finished, the worktree reminder, the token savers, and the archived and deleted chats.

use crate::kit::{self, Look, u};
use crate::page::SettingsPage;
use crate::{Changed, archive, savers};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_ui::{fmt, layer, sound};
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

impl State {
    fn is(&self, kind: Kind, what: &str) -> bool {
        self.state.as_ref().is_some_and(|s| s[kind.name()][what].as_bool() == Some(true))
    }

    /// What a saver says under its name.
    fn note(&self, kind: Kind) -> String {
        let which = kind.name();
        let on = self.is(kind, "on");
        if self.busy.contains(which) {
            return tp(if on { "cloud.saver.turningOff" } else { "cloud.saver.turningOn" }, &[("which", which)]);
        }
        let Some(s) = self.state.as_ref().map(|s| &s[which]) else { return "\u{2026}".into() };
        if !self.is(kind, "available") {
            return t("cloud.saver.unavailable");
        }
        match s["saved"].as_f64() {
            Some(saved) => tp(
                "cloud.saver.saved",
                &[("saved", &fmt::tokens(saved)), ("pct", &format!("{:.0}", s["pct"].as_f64().unwrap_or(0.0))), ("commands", &fmt::tokens(s["commands"].as_f64().unwrap_or(0.0)))],
            ),
            None => t(&format!("cloud.saver.{}.{which}", if on { "on" } else { "off" })),
        }
    }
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

    /// Puts a saver into the AIs' settings or takes it out, in the background.
    fn set_saver(&mut self, kind: Kind, on: bool, cx: &mut Context<Self>) {
        if !self.saver.busy.insert(kind.name()) {
            return;
        }
        cx.notify();
        let savers = savers(cx);
        cx.spawn(async move |this, cx| {
            let (done, state) = cx.background_executor().spawn(async move { (savers.set(kind, on), savers.state()) }).await;
            let _ = this.update(cx, |p, cx| {
                p.saver.busy.remove(kind.name());
                p.saver.state = Some(state);
                if !done {
                    layer::toast_error(t("settings.toast.failed"), cx);
                }
                crate::changed(Changed::Pref("tokenSavers"), cx);
            });
        })
        .detach();
    }

    pub(crate) fn chats(&mut self, cx: &mut Context<Self>) -> Vec<(i32, AnyElement)> {
        let group = |title: &str, rows: Vec<AnyElement>| kit::group(t(title), rows).into_any_element();
        let sound = kit::switch("sound", sound::pings(), true, t("settings.sound.tip"), |on, _, cx| {
            sound::set_pings(on);
            crate::changed(Changed::Pref("soundOn"), cx);
        });
        let sound = kit::line(t("settings.sound"), t("settings.sound.hint"), sound);
        let finished = kit::line(t("settings.finished"), t("settings.finished.hint"), kit::pref("notifyDone", true, true, t("settings.finished.tip")));
        let mut out = vec![(10, group("settings.g.sound", vec![sound.into_any_element(), finished.into_any_element()]))];
        // The Windows app never had the reminder.
        if cfg!(target_os = "macos") {
            let row = kit::line(t("settings.worktree"), t("settings.worktree.hint"), kit::pref("worktreeNudge", true, true, t("settings.worktree.tip")));
            out.push((20, group("settings.g.worktrees", vec![row.into_any_element()])));
        }
        let savers = Kind::ALL.into_iter().map(|kind| {
            let which = kind.name();
            let this = cx.weak_entity();
            let able = self.saver.is(kind, "available") && !self.saver.busy.contains(which);
            let switch = kit::switch(SharedString::from(format!("saver-{which}")), self.saver.is(kind, "on"), able, tp("cloud.saver.turn", &[("which", which)]), move |on, _, cx| {
                let _ = this.update(cx, |p, cx| p.set_saver(kind, on, cx));
            });
            let title = div().flex().items_center().gap(u(9.6)).child(t(&format!("settings.saver.{which}"))).child(kit::tag(which));
            kit::line(title, self.saver.note(kind), switch).into_any_element()
        });
        out.push((30, group("settings.g.savers", savers.collect())));
        let show = |id: &'static str, tab: archive::Tab| kit::button(id, t("settings.show"), Look::Plain, true, move |_, window, cx| archive::open(tab, window, cx));
        out.push((
            40,
            group(
                "settings.g.archived",
                vec![
                    kit::line(t("settings.archived"), t("settings.archived.hint"), show("show-archived", archive::Tab::Archived)).into_any_element(),
                    kit::line(t("settings.deleted"), t("settings.deleted.hint"), show("show-deleted", archive::Tab::Deleted)).into_any_element(),
                ],
            ),
        ));
        out
    }
}

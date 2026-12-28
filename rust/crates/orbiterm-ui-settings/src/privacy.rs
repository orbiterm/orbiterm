//! Settings > Privacy: what leaves this computer or is shown to others. The profile, comments and friends' parts belong to the
//! account crate and join through `register_group`; the token counts, the notes AI, Discord and the legal links are here.

use crate::page::SettingsPage;
use crate::{Changed, host, kit};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{prefs, t, tp};
use orbiterm_cloud::cloud::Cloud;
use orbiterm_notes::ai::{self, Mode};
use orbiterm_ui::controls::{segments, switch};
use orbiterm_ui::online::Online;
use orbiterm_ui::{ask, c, em, layer};

#[derive(Default)]
pub struct State;

fn machine() -> &'static str {
    crate::claude::MACHINE
}

fn set_ai(mode: Mode, cx: &mut App) {
    ai::set_mode(mode);
    host(cx).notes_ai_changed(cx);
    crate::changed(Changed::Pref(ai::KEY), cx);
}

impl SettingsPage {
    pub(crate) fn privacy(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Vec<(i32, AnyElement)> {
        let mut out: Vec<(i32, AnyElement)> = Vec::new();

        // The token counts.
        let share = Cloud::share_tokens();
        let cloud = Online::global(cx).map(|o| o.read(cx).cloud.clone());
        let has_cloud = cloud.is_some();
        let mut sw = switch("share-tokens", share, t("settings.tks.tip"), move |on, _, cx| {
            let Some(cloud) = Online::global(cx).map(|o| o.read(cx).cloud.clone()) else { return };
            cloud.set_share_tokens(on);
            layer::toast(tp(if on { "cloud.tokens.shareOn" } else { "cloud.tokens.shareOff" }, &[("machine", machine())]), cx);
            crate::changed(Changed::Pref("shareTokens"), cx);
        });
        if !has_cloud {
            sw = sw.opacity(0.4).cursor_not_allowed();
        }
        out.push((40, kit::group(t("settings.g.friendsBoard"), vec![kit::line(t("settings.tks"), tp("settings.tks.hint", &[("machine", machine())]), sw).into_any_element()]).into_any_element()));

        // What AI may do with the notes.
        let mode = ai::mode();
        let modes: Vec<(Mode, SharedString)> = [Mode::Off, Mode::Read, Mode::Write].into_iter().map(|m| (m, t(&format!("settings.na.{}", m.name())).into())).collect();
        let seg = segments("notes-ai", &mode, &modes, |m, window, cx| {
            let m = *m;
            if m == Mode::Off {
                set_ai(m, cx);
                return;
            }
            let key = m.name();
            ask::ask(
                t(&format!("notewin.ai.{key}.title")),
                t(&format!("notewin.ai.{key}.text")),
                vec![(t("common.cancel"), ask::Kind::Plain), (t(&format!("notewin.ai.{key}.ok")), ask::Kind::Main)],
                window,
                cx,
                move |answer, _, cx| {
                    if answer == Some(1) {
                        set_ai(m, cx);
                    }
                },
            );
        });
        out.push((50, kit::group(t("settings.g.notesAi"), vec![kit::line(t("settings.na"), t(&format!("cloud.notesai.{}", mode.name())), seg).into_any_element()]).into_any_element()));
        out.push((51, kit::note(t("settings.na.note1")).into_any_element()));
        out.push((
            52,
            div()
                .flex()
                .flex_wrap()
                .gap(em(0.3))
                .text_color(c("txt3"))
                .text_size(em(0.9))
                .pb(em(1.2))
                .child(t("settings.na.note2").split("{link}").next().unwrap_or_default().to_owned())
                .child(kit::link("na-link", t("settings.notesAi")).on_click(cx.listener(|p, _, _, cx| p.show("claude", cx))))
                .into_any_element(),
        ));

        // Discord.
        let discord = host(cx).discord();
        let on = prefs::bool("discordPresence", true);
        let note = match (discord, on) {
            (None, _) => t("cloud.discord.unavailable"),
            (Some(_), false) => t("cloud.discord.off"),
            (Some(true), true) => tp("cloud.discord.on", &[("machine", machine())]),
            (Some(false), true) => tp("cloud.discord.waiting", &[("machine", machine())]),
        };
        let toggle = |id: &'static str, key: &'static str, default: bool, tip: &'static str| {
            let mut s = switch(id, prefs::bool(key, default), t(tip), move |on, _, cx| {
                prefs::set(key, on);
                crate::changed(Changed::Pref(key), cx);
            });
            if discord.is_none() {
                s = s.opacity(0.4).cursor_not_allowed();
            }
            s
        };
        let mut rows = vec![kit::line(t("settings.dc"), note, toggle("dc-on", "discordPresence", true, "settings.dc.tip")).into_any_element()];
        if on && discord.is_some() {
            rows.push(kit::sub(kit::line(t("settings.dc.proj"), t("settings.dc.proj.hint"), toggle("dc-proj", "discordPresenceProject", false, "settings.dc.proj.tip"))).into_any_element());
            rows.push(kit::sub(kit::line(t("settings.dc.act"), t("settings.dc.act.hint"), toggle("dc-act", "discordPresenceActive", true, "settings.dc.act.tip"))).into_any_element());
        }
        out.push((60, kit::group(t("settings.g.discord"), rows).into_any_element()));

        // The rules in writing.
        let legal = t("settings.legal");
        let mut parts: Vec<AnyElement> = Vec::new();
        let mut rest = legal.as_str();
        while let Some(open) = rest.find('{') {
            parts.push(div().child(rest[..open].to_owned()).into_any_element());
            let Some(close) = rest[open..].find('}') else { break };
            let name = &rest[open + 1..open + close];
            let (text, url): (String, &str) = match name {
                "privacy" => (t("settings.legal.privacy"), "https://orbiterm.dev/privacy/"),
                "terms" => (t("settings.legal.terms"), "https://orbiterm.dev/terms/"),
                _ => ("privacy@orbiterm.dev".to_owned(), "mailto:privacy@orbiterm.dev"),
            };
            parts.push(kit::link(SharedString::from(format!("legal-{name}")), text).on_click(move |_, _, cx| host(cx).open_url(url, cx)).into_any_element());
            rest = &rest[open + close + 1..];
        }
        parts.push(div().child(rest.to_owned()).into_any_element());
        out.push((900, div().flex().flex_wrap().text_color(c("txt3")).text_size(em(0.9)).py(em(0.6)).children(parts).into_any_element()));
        out
    }
}

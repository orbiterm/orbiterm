//! Settings > Privacy: what leaves this computer or is shown to others. The profile, its comments and the friends' board belong to
//! the crate with the account and join through `register_group`; the token counts, the notes AI, Discord and the rules are here.

use crate::claude::MACHINE;
use crate::page::SettingsPage;
use crate::{Changed, host, kit};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{prefs, t, tp};
use orbiterm_cloud::cloud::Cloud;
use orbiterm_notes::ai::{self, Mode};
use orbiterm_ui::online::Online;
use orbiterm_ui::{ask, layer};

/// Where the friends' board stands in Privacy: a crate that puts its own group there has the token counts' row in it too.
pub const FRIENDS_BOARD: i32 = 30;

/// The row "share my token counts": in our own group, or in the friends' board of the crate that has the rest of it.
pub fn share_tokens_row(cx: &App) -> AnyElement {
    let hint = tp("settings.tks.hint", &[("machine", MACHINE)]);
    let switch = kit::switch("shareTokens", Cloud::share_tokens(), Online::global(cx).is_some(), t("settings.tks.tip"), |on, _, cx| {
        let Some(online) = Online::global(cx) else { return };
        online.read(cx).cloud.set_share_tokens(on);
        layer::toast(tp(if on { "cloud.tokens.shareOn" } else { "cloud.tokens.shareOff" }, &[("machine", MACHINE)]), cx);
        crate::changed(Changed::Pref("shareTokens"), cx);
    });
    kit::line(t("settings.tks"), hint, switch).into_any_element()
}

fn apply_ai(mode: Mode, cx: &mut App) {
    ai::set_mode(mode);
    host(cx).notes_ai_changed(cx);
    crate::changed(Changed::Pref(ai::KEY), cx);
}

/// Less goes at once; the AIs seeing or changing the notes asks first, with Cancel on Return.
fn set_ai(to: Mode, window: &mut Window, cx: &mut App) {
    let rank = |m: Mode| [Mode::Off, Mode::Read, Mode::Write].iter().position(|x| *x == m);
    if rank(to) <= rank(ai::mode()) {
        if to != ai::mode() {
            apply_ai(to, cx);
        }
        return;
    }
    let text = |part: &str| t(&format!("notewin.ai.{}.{part}", to.name()));
    let look = if to == Mode::Write { ask::Look::Warning } else { ask::Look::Info };
    ask::system(look).ask(text("title"), text("text"), vec![(t("common.cancel"), ask::Kind::Plain), (text("ok"), ask::Kind::Plain)], window, cx, move |answer, _, cx| {
        if answer == Some(1) {
            apply_ai(to, cx);
        }
    });
}

impl SettingsPage {
    pub(crate) fn privacy(&mut self, cx: &mut Context<Self>) -> Vec<(i32, AnyElement)> {
        let mut out: Vec<(i32, AnyElement)> = Vec::new();
        if !crate::extras(cx).1.iter().any(|p| p.pane == "privacy" && p.order == FRIENDS_BOARD) {
            out.push((FRIENDS_BOARD, kit::group(t("settings.g.friendsBoard"), vec![share_tokens_row(cx)]).into_any_element()));
        }

        // What AI may do with the notes.
        let mode = ai::mode();
        let modes: Vec<(Mode, SharedString)> = [Mode::Off, Mode::Read, Mode::Write].map(|m| (m, t(&format!("settings.na.{}", m.name())).into())).to_vec();
        let choice = kit::segments("notes-ai", Some(&mode), &modes, true, |m, window, cx| set_ai(*m, window, cx));
        let link = kit::sentence("na-note", &t("settings.na.note2"), &[("link", t("settings.notesAi"))], |_, window, cx| {
            crate::close_settings(window, cx);
            host(cx).open_notes_ai(window, cx);
        });
        out.push((
            40,
            kit::group(t("settings.g.notesAi"), vec![kit::line(t("settings.na"), t(&format!("cloud.notesai.{}", mode.name())), choice).into_any_element()])
                .child(kit::note(t("settings.na.note1")))
                .child(kit::note(link))
                .into_any_element(),
        ));

        // Discord.
        let discord = host(cx).discord();
        let able = discord.is_some();
        let on = prefs::bool("discordPresence", true);
        let note = match discord {
            None => t("cloud.discord.unavailable"),
            _ if !on => t("cloud.discord.off"),
            Some(true) => t("cloud.discord.on"),
            Some(false) => tp("cloud.discord.waiting", &[("machine", MACHINE)]),
        };
        let mut rows = vec![kit::line(t("settings.dc"), note, kit::pref("discordPresence", true, able, t("settings.dc.tip"))).into_any_element()];
        if on {
            rows.push(kit::sub(t("settings.dc.proj"), t("settings.dc.proj.hint"), kit::pref("discordPresenceProject", false, able, t("settings.dc.proj.tip"))).into_any_element());
            rows.push(kit::sub(t("settings.dc.act"), t("settings.dc.act.hint"), kit::pref("discordPresenceActive", true, able, t("settings.dc.act.tip"))).into_any_element());
        }
        out.push((50, kit::group(t("settings.g.discord"), rows).into_any_element()));

        // The rules in writing.
        const MAIL: &str = "privacy@orbiterm.dev";
        let links = [("privacy", t("settings.legal.privacy")), ("terms", t("settings.legal.terms")), ("mail", MAIL.to_owned())];
        let legal = kit::sentence("legal", &t("settings.legal"), &links, |mark, _, cx| {
            let url = if mark == "mail" { format!("mailto:{MAIL}") } else { format!("https://orbiterm.dev/{mark}/") };
            host(cx).open_url(&url, cx);
        });
        out.push((900, kit::note(legal).into_any_element()));
        out
    }
}

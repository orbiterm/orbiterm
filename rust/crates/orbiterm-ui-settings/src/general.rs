//! Settings > General: the language, the notices, the updates, the battery and the memory.

use crate::kit::{self, Look};
use crate::page::SettingsPage;
use crate::notices::{FEED, HIT, notices};
use crate::{Changed, host, update};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::i18n::{self, LANGUAGES};
use orbiterm_base::{prefs, t, tp};
use orbiterm_cloud::cloud::{Link, State as Cloud, Updating};
use orbiterm_engine::cleanup;
use orbiterm_ui::controls::{Picked, Select};
use orbiterm_ui::online::Online;
use orbiterm_ui::{c, fmt, layer};

pub struct State {
    lang: Entity<Select>,
    /// The user asked for updates and waits for the answer.
    asked: bool,
    _subs: Vec<Subscription>,
}

fn options() -> Vec<(SharedString, SharedString)> {
    let mut out: Vec<(SharedString, SharedString)> = vec![("system".into(), t("settings.language.system").into())];
    out.extend(LANGUAGES.iter().map(|l| (SharedString::from(l.code.clone()), SharedString::from(l.name.clone()))));
    out
}

impl State {
    pub fn new(_: &mut Window, cx: &mut Context<SettingsPage>) -> Self {
        let lang = cx.new(|_| Select::new(options(), i18n::setting(), t("settings.language")));
        let mut subs = vec![cx.subscribe(&lang, |_, _, Picked(code): &Picked, cx| {
            i18n::set(code.as_ref());
            crate::changed(Changed::Language, cx);
        })];
        let kept = notices(cx);
        subs.push(cx.observe(&kept, |_, _, cx| cx.notify()));
        if let Some(online) = Online::global(cx) {
            subs.push(cx.observe(&online, |p, online, cx| {
                let state = &online.read(cx).state;
                if p.general.asked && !state.checking {
                    p.general.asked = false;
                    if state.link == Link::Unreachable {
                        layer::toast_error(t("errors.offline"), cx);
                    }
                }
            }));
        }
        State { lang, asked: false, _subs: subs }
    }

    pub fn fill(&mut self, cx: &mut Context<SettingsPage>) {
        self.lang.update(cx, |s, cx| s.set(options(), i18n::setting(), cx));
    }
}

/// How far the download is, with the space before it (" 42%").
fn pct(s: &Cloud) -> String {
    s.update_progress.map_or(String::new(), |p| format!(" {}", fmt::percent(p, 0)))
}

/// What the app is doing about an update now ("updating 0.42.0 37%").
pub fn updating(s: &Cloud) -> Option<String> {
    Some(match s.updating.as_ref()? {
        Updating::Downloading(v) => format!("{} {v}{}", t("cloud.update.updating"), pct(s)),
        Updating::Restarting(v) => tp("window.update.restarting", &[("version", v)]),
    })
}

/// Beside the version: what is known about the updates.
fn status(s: &Cloud) -> Option<(String, Hsla)> {
    if let Some(now) = updating(s) {
        return Some((now, c("accent-soft")));
    }
    if let Some(new) = &s.update {
        let mut text = format!("{} {}", new.version, if s.update_ready { t("cloud.info.ready") } else { tp("cloud.info.downloading", &[("pct", &pct(s))]) });
        if s.xp_paused {
            text += &format!(" \u{b7} {}", t("cloud.info.xpPaused"));
        }
        return Some((text, if s.xp_paused { c("red") } else { c("accent-soft") }));
    }
    if s.checking {
        return Some((t("cloud.info.checking"), c("dim")));
    }
    s.checked_at.map(|at| (tp("cloud.info.upToDate", &[("when", &fmt::since(at))]), c("dim")))
}

/// What this system calls its battery saver.
fn saver() -> &'static str {
    if cfg!(target_os = "macos") {
        return "Low Power Mode";
    }
    // "Windows 11 Pro (10.0.26100)": it has a new name since that build.
    static BUILD: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    let build = *BUILD.get_or_init(|| orbiterm_cloud::platform::os_version().trim_end_matches(')').rsplit('.').next().and_then(|n| n.parse().ok()).unwrap_or(0));
    if build >= 26100 { "Energy Saver" } else { "Battery Saver" }
}

impl SettingsPage {
    pub(crate) fn general(&mut self, cx: &mut Context<Self>) -> Vec<(i32, AnyElement)> {
        let machine = crate::claude::MACHINE;
        let mut out = vec![(10, kit::group(t("settings.g.language"), vec![kit::line(t("settings.language"), t("settings.language.hint"), self.general.lang.clone()).into_any_element()]).into_any_element())];
        out.push((15, self.notifications(cx).into_any_element()));
        out.push((20, self.updates(cx).into_any_element()));
        out.push((
            30,
            kit::group(
                t("settings.g.battery"),
                vec![
                    kit::line(t("settings.power"), tp("settings.power.hint", &[("threshold", "20"), ("saver", saver())]), kit::pref("powerSaveAuto", true, true, t("settings.power.tip")))
                        .into_any_element(),
                ],
            )
            .into_any_element(),
        ));
        // On the Mac the sessions always outlive the app.
        if cfg!(windows) {
            let row = kit::line(t("settings.sessions.endOnQuit"), t("settings.sessions.endOnQuit.hint"), kit::pref("endSessionsOnQuit", false, true, t("settings.sessions.endOnQuit.tip")));
            out.push((40, kit::group(t("settings.g.sessions"), vec![row.into_any_element()]).into_any_element()));
        }

        // The memory.
        let suggest = cleanup::suggest();
        let swaps: Vec<(i64, SharedString)> = [2, 4, 8].into_iter().map(|g| (g, format!("{g} GB").into())).collect();
        let idles: Vec<(i64, SharedString)> = [(1, "h1"), (12, "h12"), (24, "d1"), (72, "d3")].into_iter().map(|(h, k)| (h, t(&format!("settings.cu.{k}")).into())).collect();
        let keep = |key: &'static str| {
            move |n: &i64, _: &mut Window, cx: &mut App| {
                prefs::set(key, *n);
                crate::changed(Changed::Pref(key), cx);
            }
        };
        let mut rows = vec![kit::line(t("settings.cu"), tp("settings.cu.hint", &[("machine", machine)]), kit::pref("cleanupSuggest", true, true, t("settings.cu.tip"))).into_any_element()];
        if suggest {
            let swap = kit::segments("cu-swap", Some(&cleanup::swap_gb()), &swaps, true, keep("cleanupSwapGB"));
            rows.push(kit::sub(t("settings.cu.swap"), tp("settings.cu.swap.hint", &[("machine", machine)]), swap).into_any_element());
        }
        let idle = kit::segments("cu-idle", Some(&(cleanup::idle_hours() as i64)), &idles, true, keep("cleanupIdleHours"));
        rows.push(kit::line(t("settings.cu.idle"), t("settings.cu.idle.hint"), idle).into_any_element());
        let open = kit::button("cleanup-open", t("settings.cu.open"), Look::Plain, true, |_, window, cx| host(cx).open_cleanup(window, cx));
        rows.push(kit::line(t("settings.cu.now"), t(if cfg!(windows) { "settings.cu.now.hintWin" } else { "settings.cu.now.hint" }), open).into_any_element());
        out.push((50, kit::group(t("settings.g.memory"), rows).into_any_element()));
        out
    }

    /// What you are told of the others; both are kept with the account, so they wait for the server's answer.
    fn notifications(&self, cx: &mut Context<Self>) -> Div {
        let (kept, this) = (notices(cx), cx.weak_entity());
        let switch = |key: &'static str, tip: &str| {
            let (now, kept) = (kept.read(cx), kept.clone());
            kit::switch(key, now.on(key), now.known(), t(tip), move |on, _, cx| kept.update(cx, |n, cx| n.choose(key, on, cx)))
        };
        let announce = kit::line(t("settings.announce"), t("settings.announce.hint"), switch(FEED, "settings.announce.tip"));
        let hit = kit::line(t("settings.hit"), t("settings.hit.hint"), switch(HIT, "settings.hit"));
        let link = kit::sentence("hit-note", &t("settings.hit.note"), &[("link", t("settings.hit.noteLink"))], move |_, window, cx| {
            let _ = this.update(cx, |p, cx| p.show_board(window, cx));
        });
        kit::group(t("settings.g.notifications"), vec![announce.into_any_element(), div().child(hit).child(kit::note(link)).into_any_element()])
    }

    fn updates(&self, cx: &mut Context<Self>) -> Div {
        let state = Online::global(cx).map(|o| o.read(cx).state.clone());
        let status = state.as_ref().and_then(status);
        let idle = state.as_ref().is_some_and(|s| !s.checking && s.updating.is_none());
        let offer = state.as_ref().is_some_and(|s| s.update.is_some() && s.updating.is_none());
        let right_away = state.as_ref().map_or_else(|| prefs::bool("updateRightAway", false), |s| s.update_right_away);
        let this = cx.weak_entity();

        let version = div()
            .flex()
            .flex_wrap()
            .justify_end()
            .items_center()
            .gap(kit::u(12.0))
            .child(kit::value(host(cx).app_version()))
            .children(status.map(|(text, color)| div().text_color(color).text_size(kit::u(13.0)).child(text)))
            // What's new is only on the Mac.
            .when(cfg!(target_os = "macos"), |d| {
                d.child(kit::button("whats-new", t("cloud.info.whatsNew"), Look::Plain, true, |_, window, cx| host(cx).open_whats_new(window, cx)).tooltip(orbiterm_ui::tip(t("cloud.info.whatsNewTip"))))
            });
        let check = kit::button("check-updates", t("cloud.info.check"), Look::Plain, idle, move |_, _, cx| {
            let Some(online) = Online::global(cx) else { return };
            let _ = this.update(cx, |p, _| p.general.asked = true);
            online.read(cx).cloud.check_for_updates();
        });
        let buttons = div().flex().items_center().gap(kit::u(12.0)).child(check).when(offer, |d| d.child(kit::button("update-open", t("cloud.update.now"), Look::Main, true, |_, window, cx| update::open(window, cx))));
        let switch = kit::switch("updateRightAway", right_away, true, t("cloud.info.rightTip"), |on, _, cx| {
            match Online::global(cx) {
                Some(o) => o.read(cx).cloud.set_update_right_away(on),
                None => prefs::set("updateRightAway", on),
            }
            crate::changed(Changed::Pref("updateRightAway"), cx);
        });
        kit::group(
            t("settings.g.updates"),
            vec![
                kit::line(t("cloud.info.version"), "", version).into_any_element(),
                kit::line(t("cloud.info.updates"), t("cloud.info.updatesHint"), buttons).into_any_element(),
                kit::line(t("cloud.info.right"), t("cloud.info.rightHint"), switch).into_any_element(),
            ],
        )
    }
}

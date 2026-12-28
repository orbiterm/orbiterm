//! Settings > General: the language, the updates, the battery and the memory.

use crate::page::SettingsPage;
use crate::{Changed, host, kit, update};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::i18n::{self, LANGUAGES};
use orbiterm_base::{now_ms, prefs, t, tp};
use orbiterm_ui::controls::{Look, Picked, Select, button, off, segments, switch};
use orbiterm_ui::online::Online;
use orbiterm_ui::{c, em, fmt};

pub struct State {
    lang: Entity<Select>,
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
        let sub = cx.subscribe(&lang, |_, _, Picked(code): &Picked, cx| {
            i18n::set(code.as_ref());
            crate::changed(Changed::Language, cx);
        });
        State { lang, _subs: vec![sub] }
    }

    pub fn language_changed(&mut self, cx: &mut Context<SettingsPage>) {
        let now = i18n::setting();
        self.lang.update(cx, |s, cx| s.set(options(), now, cx));
    }
}

impl SettingsPage {
    pub(crate) fn general(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<(i32, AnyElement)> {
        let _ = window;
        let mut out: Vec<(i32, AnyElement)> = Vec::new();
        let machine = crate::claude::MACHINE;

        out.push((
            10,
            kit::group(t("settings.g.language"), vec![kit::line(t("settings.language"), t("settings.language.hint"), div().min_w(em(14.0)).child(self.general.lang.clone())).into_any_element()]).into_any_element(),
        ));

        // The updates.
        let online = Online::global(cx).map(|o| o.read(cx).state.clone());
        let version = host(cx).app_version();
        let status = match &online {
            None => String::new(),
            Some(s) if s.update_ready => t("cloud.info.ready"),
            Some(s) if s.update.is_some() && s.update_progress.is_some() => {
                let pct = s.update_progress.map_or(String::new(), |p| format!(" {:.0}%", p * 100.0));
                format!("{} {}", s.update.as_ref().map(|r| r.version.clone()).unwrap_or_default(), tp("cloud.info.downloading", &[("pct", &pct)]))
            }
            Some(s) if s.update.is_some() => format!("{} {}", s.update.as_ref().map(|r| r.version.clone()).unwrap_or_default(), if s.xp_paused { t("cloud.info.xpPaused") } else { String::new() }).trim().to_owned(),
            Some(s) if s.checking => t("cloud.info.checking"),
            Some(s) => s.checked_at.map(|at| tp("cloud.info.upToDate", &[("when", &fmt::ago(at).to_string())])).unwrap_or_default(),
        };
        let has_update = online.as_ref().is_some_and(|s| s.update.is_some());
        let busy = online.as_ref().is_some_and(|s| s.checking);
        let right_away = online.as_ref().map_or_else(|| prefs::bool("updateRightAway", false), |s| s.update_right_away);
        let check = {
            let b = button("check-updates", t("cloud.info.check"), Look::Plain);
            if online.is_none() || busy { off(b) } else { b.on_click(|_, _, cx| if let Some(o) = Online::global(cx) { o.read(cx).cloud.check_for_updates() }) }
        };
        let mut buttons = div().flex().items_center().gap(em(0.6)).child(check);
        if has_update {
            buttons = buttons.child(button("update-open", t("cloud.update.now"), Look::Main).on_click(|_, window, cx| update::open(window, cx)));
        }
        buttons = buttons.child(button("whats-new", t("cloud.info.whatsNew"), Look::Quiet).tooltip(orbiterm_ui::tip(t("cloud.info.whatsNewTip"))).on_click(|_, window, cx| host(cx).open_whats_new(window, cx)));
        let sw = {
            let s = switch("update-right-away", right_away, t("cloud.info.rightTip"), |on, _, cx| {
                if let Some(o) = Online::global(cx) {
                    o.read(cx).cloud.set_update_right_away(on);
                } else {
                    prefs::set("updateRightAway", on);
                }
                crate::changed(Changed::Pref("updateRightAway"), cx);
            });
            s
        };
        out.push((
            20,
            kit::group(
                t("settings.g.updates"),
                vec![
                    kit::line(t("cloud.info.version"), status, div().text_color(c("hi")).child(version)).into_any_element(),
                    kit::line(t("cloud.info.updates"), t("cloud.info.updatesHint"), buttons).into_any_element(),
                    kit::line(t("cloud.info.right"), t("cloud.info.rightHint"), sw).into_any_element(),
                ],
            )
            .into_any_element(),
        ));

        // The battery.
        let saver = prefs::bool("powerSaveAuto", true);
        out.push((
            30,
            kit::group(
                t("settings.g.battery"),
                vec![
                    kit::line(
                        t("settings.power"),
                        tp("settings.power.hint", &[("threshold", "20"), ("saver", if cfg!(target_os = "macos") { "Low Power Mode" } else { "Battery Saver" })]),
                        switch("power-auto", saver, t("settings.power.tip"), |on, _, cx| {
                            prefs::set("powerSaveAuto", on);
                            crate::changed(Changed::Pref("powerSaveAuto"), cx);
                        }),
                    )
                    .into_any_element(),
                ],
            )
            .into_any_element(),
        ));

        // Windows: what happens to the sessions when the app closes.
        if cfg!(windows) {
            let on = prefs::bool("endSessionsOnQuit", false);
            out.push((
                40,
                kit::group(
                    t("settings.g.sessions"),
                    vec![
                        kit::line(
                            t("settings.sessions.endOnQuit"),
                            t("settings.sessions.endOnQuit.hint"),
                            switch("end-on-quit", on, t("settings.sessions.endOnQuit.tip"), |on, _, cx| {
                                prefs::set("endSessionsOnQuit", on);
                                crate::changed(Changed::Pref("endSessionsOnQuit"), cx);
                            }),
                        )
                        .into_any_element(),
                    ],
                )
                .into_any_element(),
            ));
        }

        // The memory.
        let suggest = prefs::bool("cleanupSuggest", true);
        let swap = prefs::number("cleanupSwapGB").map_or(4, |n| n as i64);
        let idle = prefs::number("cleanupIdleHours").map_or(24, |n| n as i64);
        let swaps: Vec<(i64, SharedString)> = [2, 4, 8].into_iter().map(|g| (g, format!("{g} GB").into())).collect();
        let idles: Vec<(i64, SharedString)> = [(1, "h1"), (12, "h12"), (24, "d1"), (72, "d3")].into_iter().map(|(h, k)| (h, t(&format!("settings.cu.{k}")).into())).collect();
        let mut rows: Vec<AnyElement> = vec![
            kit::line(
                t("settings.cu"),
                tp("settings.cu.hint", &[("machine", machine)]),
                switch("cleanup-suggest", suggest, t("settings.cu.tip"), |on, _, cx| {
                    prefs::set("cleanupSuggest", on);
                    crate::changed(Changed::Pref("cleanupSuggest"), cx);
                }),
            )
            .into_any_element(),
        ];
        if suggest {
            rows.push(
                kit::sub(kit::line(
                    t("settings.cu.swap"),
                    tp("settings.cu.swap.hint", &[("machine", machine)]),
                    segments("cu-swap", &swap, &swaps, |g, _, cx| {
                        prefs::set("cleanupSwapGB", *g);
                        crate::changed(Changed::Pref("cleanupSwapGB"), cx);
                    }),
                ))
                .into_any_element(),
            );
        }
        rows.push(
            kit::line(
                t("settings.cu.idle"),
                t("settings.cu.idle.hint"),
                segments("cu-idle", &idle, &idles, |h, _, cx| {
                    prefs::set("cleanupIdleHours", *h);
                    crate::changed(Changed::Pref("cleanupIdleHours"), cx);
                }),
            )
            .into_any_element(),
        );
        rows.push(
            kit::line(
                t("settings.cu.now"),
                t(if cfg!(windows) { "settings.cu.now.hintWin" } else { "settings.cu.now.hint" }),
                button("cleanup-open", t("settings.cu.open"), Look::Plain).on_click(|_, window, cx| host(cx).open_cleanup(window, cx)),
            )
            .into_any_element(),
        );
        out.push((50, kit::group(t("settings.g.memory"), rows).into_any_element()));
        let _ = now_ms();
        out
    }
}

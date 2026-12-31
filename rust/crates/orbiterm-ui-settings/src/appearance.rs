//! Settings > Appearance: the theme, the companion, the interface's text, the terminals' text and the AIs' colours.

use crate::fonts;
use crate::kit::{self, Look, u};
use crate::page::SettingsPage;
use crate::{Changed, MascotAsset, host};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{prefs, t, themes, tp};
use orbiterm_cloud::client::STAGING;
use orbiterm_model::aicolors;
use orbiterm_model::shortcuts::Shortcuts;
use orbiterm_model::termlook::{TerminalFont, TerminalSize};
use orbiterm_term::settings as term;
use orbiterm_ui::controls::{Picked, Select};
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::motion::{ms, toward};
use orbiterm_ui::scope::cpx;
use orbiterm_ui::{c, fmt, hair, layer, line, mono, shape, sysmono};

pub const UI_SCALES: [f64; 4] = [1.0, 1.1, 1.25, 1.4];
pub const MASCOT_CREDIT: &str = "Model: Mei Sakuraniwa \u{a9} ProjectCorelinjp";
/// What the licences ask for (VRoid: that phrase; WalkLoop: its readme's form).
const MASCOT_CREDITS: [&str; 3] = [
    "Character animation credits to pixiv Inc.'s VRoid Project",
    "モーション：WalkLoop_v1_MotionDa／AirisuAsbel（だらてん） https://daraten.booth.pm/",
    "Motions: Sachi (sachi2222, CC0), rerofumi (CC0), Maron Yatsuhashi, miracorabo",
];
/// Her model's size in megabytes, until a download says it.
const MASCOT_MB: u64 = 34;

pub struct State {
    font: Entity<Select>,
    /// Whether the AIs use the theme's colours: read from their own files, None until that is done.
    ai: Option<bool>,
    ai_busy: bool,
    _sub: Subscription,
}

impl State {
    pub fn new(_: &mut Window, cx: &mut Context<SettingsPage>) -> Self {
        let font = cx.new(|_| Select::new(font_options(), font_value(), t("settings.termFont.tip")).native());
        let sub = cx.subscribe(&font, |_, _, Picked(family): &Picked, cx| {
            if TerminalFont::set((!family.is_empty()).then_some(family.as_ref()), &term::has_font) {
                terminal_changed(cx);
            } else {
                layer::toast_error(t("settings.toast.failed"), cx);
            }
        });
        State { font, ai: None, ai_busy: false, _sub: sub }
    }

    /// The list of fonts again: found, picked or in another language.
    pub fn fill(&mut self, cx: &mut Context<SettingsPage>) {
        self.font.update(cx, |s, cx| s.set(font_options(), font_value(), cx));
    }
}

/// The usual family first, as it came; the others by name.
fn font_options() -> Vec<(SharedString, SharedString)> {
    let (usual, from_iterm) = fonts::usual();
    let first = if from_iterm { format!("{usual}{}", t("fonts.asInIterm")) } else { usual.clone() };
    let now = [fonts::current()];
    let others = fonts::families().unwrap_or(&now).iter().filter(|f| **f != usual);
    std::iter::once(("".into(), first.into())).chain(others.map(|f| (f.clone().into(), f.clone().into()))).collect()
}

fn font_value() -> SharedString {
    let now = fonts::current();
    if now == fonts::usual().0 { "".into() } else { now.into() }
}

fn terminal_changed(cx: &mut App) {
    host(cx).terminal_look_changed(cx);
    crate::changed(Changed::TerminalLook, cx);
}

pub fn mascot_on() -> bool {
    prefs::bool("mascotEnabled", STAGING)
}

pub fn set_mascot(on: bool, cx: &mut App) {
    prefs::set("mascotEnabled", on);
    crate::changed(Changed::Pref("mascotEnabled"), cx);
}

/// How naughty she is, 0 to 3, and the names of the levels.
pub fn mischief() -> i64 {
    prefs::number("mascotMischief").filter(|n| (0.0..=3.0).contains(n)).map_or(if STAGING { 3 } else { 1 }, |n| n as i64)
}

pub fn mischief_names() -> Vec<(i64, SharedString)> {
    (0..4).map(|i| (i, t(&format!("settings.mischief.{i}")).into())).collect()
}

pub fn set_mischief(level: &i64, _: &mut Window, cx: &mut App) {
    prefs::set("mascotMischief", *level);
    crate::changed(Changed::Pref("mascotMischief"), cx);
}

/// Whether she can be switched on: her model is here.
pub fn mascot_ready(cx: &App) -> bool {
    matches!(host(cx).mascot_asset(cx), None | Some(MascotAsset::Ready))
}

/// What stands where her switch goes while her model isn't here. Settings and the Themes page both show it.
pub fn mascot_slot(cx: &App) -> Option<AnyElement> {
    let get = |label: String| {
        kit::button("mascot-get", label, Look::Main, true, |_, _, cx| {
            host(cx).mascot_get(cx);
            crate::redraw(cx);
        })
        .h(u(36.0))
        .px(u(18.0))
        .rounded(u(8.0))
        .text_size(u(14.0))
        .transition(ms(120).only(&[Fading::Shadow]))
    };
    Some(match host(cx).mascot_asset(cx)? {
        MascotAsset::Ready => return None,
        MascotAsset::Missing => get(tp("cloud.mascot.get", &[("mb", &MASCOT_MB.to_string())])).into_any_element(),
        MascotAsset::Failed => {
            div().flex().items_center().gap(u(12.0)).child(div().text_color(c("txt")).text_size(u(12.0)).line_height(relative(1.3)).child(t("cloud.mascot.failed"))).child(get(t("common.retry"))).into_any_element()
        }
        MascotAsset::Downloading { got, total } => {
            let share = if total > 0 { (got as f32 / total as f32).min(1.0) } else { 0.0 };
            let of = if total > 0 { (total + 524_288) / 1_048_576 } else { MASCOT_MB };
            div()
                .flex()
                .items_center()
                .gap(u(10.0))
                .child(
                    div()
                        .id("mascot-bar")
                        .role(Role::ProgressIndicator)
                        .aria_label(t("cloud.mascot.downloading"))
                        .w(u(120.0))
                        .h(u(hand::either(6.0, 8.0)))
                        .rounded(u(3.0))
                        .overflow_hidden()
                        .bg(hand::wash(0.18))
                        .child(toward("far", share, std::time::Duration::from_millis(250), |k| hand::bar(k, c("accent"), hand::RAIL).unwrap_or_else(|| div().h_full().w(relative(k)).bg(c("accent")).into_any_element())).curve(|t| t)),
                )
                .child(div().min_w(u(72.0)).text_color(c("txt")).text_size(u(12.0)).line_height(relative(1.0)).font_weight(FontWeight::SEMIBOLD).font_features(shape::tabular()).child(format!("{} / {of} MB", got / 1_048_576)))
                .child(
                    kit::button("mascot-cancel", "\u{2715}", Look::Plain, true, |_, _, cx| {
                        host(cx).mascot_cancel(cx);
                        crate::redraw(cx);
                    })
                    .size(u(28.0))
                    .px_0()
                    .rounded(u(6.0))
                    .bg(transparent_black())
                    .text_size(u(12.0))
                    .aria_label(t("cloud.mascot.cancel")),
                )
                .into_any_element()
        }
    })
}

/// The mascot's group, and her credits under it while she is on.
fn mascot(cx: &App) -> Div {
    let on = mascot_on() && mascot_ready(cx);
    let control = mascot_slot(cx).unwrap_or_else(|| kit::switch("mascot-on", on, true, t("settings.mascot.show"), |on, _, cx| set_mascot(on, cx)).into_any_element());
    // One row for the box: main has no hairline between these.
    let mut rows = div().flex().flex_col().child(kit::line("Viktoria", t("settings.mascot.hint"), control));
    if on {
        let level = kit::segments("mischief", Some(&mischief()), &mischief_names(), true, set_mischief);
        rows = rows.child(kit::line(t("settings.mascot.mischief"), t("settings.mascot.mischiefHint"), level));
    }
    if host(cx).mascot_asset(cx) == Some(MascotAsset::Ready) {
        rows = rows.child(
            div()
                .flex()
                .pt(u(8.0))
                .pb(u(4.0))
                .child(
                    div()
                        .id("mascot-remove")
                        .py(u(4.0))
                        .cursor(shape::pointer())
                        .tab_index(0)
                        .role(Role::Button)
                        .aria_label(tp("settings.mascot.remove", &[("size", &format!("{MASCOT_MB} MB"))]))
                        .text_color(c("dim"))
                        .text_size(u(13.0))
                        .line_height(relative(1.2))
                        .font_weight(FontWeight::MEDIUM)
                        .underline()
                        .hover(|s| s.text_color(c("txt")))
                        .focus_visible(|s| s.text_color(c("hi")))
                        .on_click(|_, _, cx| {
                            host(cx).mascot_remove(cx);
                            set_mascot(false, cx);
                        })
                        .child(tp("settings.mascot.remove", &[("size", &format!("{MASCOT_MB} MB"))])),
                ),
        );
    }
    let group = kit::group(t("settings.g.mascot"), vec![rows.into_any_element()]);
    if on { group.child(kit::note(div().flex().flex_col().child(MASCOT_CREDIT).children(MASCOT_CREDITS))) } else { group }
}

impl SettingsPage {
    /// The fonts of this computer and the AIs' own settings, read in the background.
    pub(crate) fn read_look(&mut self, cx: &mut Context<Self>) {
        let text = cx.text_system().clone();
        let known = fonts::families().is_some();
        cx.spawn(async move |this, cx| {
            let ai = cx.background_executor().spawn(async { aicolors::is_on() }).await;
            let _ = this.update(cx, |p, cx| {
                p.look.ai = Some(ai);
                cx.notify();
            });
            if !known {
                cx.background_executor().spawn(async move { fonts::find(&text) }).await;
                let _ = this.update(cx, |p, cx| p.look.fill(cx));
            }
        })
        .detach();
    }

    fn set_ai_colours(&mut self, on: bool, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.look.ai_busy, true) {
            return;
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (done, now) = cx.background_executor().spawn(async move { (aicolors::set(on), aicolors::is_on()) }).await;
            let _ = this.update(cx, |p, cx| {
                p.look.ai_busy = false;
                p.look.ai = Some(now);
                if let Err(e) = done {
                    tracing::warn!("AI colours: {e:#}");
                    layer::toast_error(t("settings.toast.failed"), cx);
                }
                crate::changed(Changed::Pref("aiColors"), cx);
            });
        })
        .detach();
    }

    pub(crate) fn appearance(&mut self, cx: &mut Context<Self>) -> Vec<(i32, AnyElement)> {
        let theme = div()
            .flex()
            .items_center()
            .gap(u(12.0))
            .child(kit::value(themes::chosen().spec.name.clone()))
            .child(kit::button("theme-change", t("settings.theme.change"), Look::Plain, true, |_, window, cx| {
                crate::close_settings(window, cx);
                crate::open_themes(window, cx);
            }));
        let colours = kit::group(t("settings.g.colours"), vec![kit::line(t("settings.theme"), t("settings.theme.hint"), theme).into_any_element()]);

        // The text of the interface.
        let scale = |s: f64| (s * 100.0).round() as u32;
        let sizes: Vec<(u32, SharedString)> = UI_SCALES.iter().map(|s| (scale(*s), fmt::percent(*s, 0).into())).collect();
        let size = scale(prefs::number("uiScale").filter(|s| UI_SCALES.contains(s)).unwrap_or(1.0));
        let size = kit::segments("ui-size", Some(&size), &sizes, true, |p, _, cx| {
            prefs::set("uiScale", f64::from(*p) / 100.0);
            crate::changed(Changed::InterfaceSize, cx);
        });
        // Their names are the same in every language, as in the app's own list.
        let faces: Vec<(&'static str, SharedString)> = ["mono", "system", "rounded"].map(|f| (f, f.into())).to_vec();
        let face = prefs::string("uiFont");
        let face = faces.iter().map(|f| f.0).find(|f| face.as_deref() == Some(*f)).unwrap_or("mono");
        let own = |f: &&'static str| match *f {
            "mono" => sysmono(),
            other => shape::family_of(other),
        };
        let face = kit::segments_in(own, "ui-font", Some(&face), &faces, true, |f, _, cx| {
            prefs::set("uiFont", *f);
            crate::changed(Changed::InterfaceFont, cx);
        });
        let interface = kit::group(
            t("settings.g.dashText"),
            vec![kit::line(t("settings.size"), t("settings.dashSize.hint"), size).into_any_element(), kit::line(t("settings.font"), t("settings.dashFont.hint"), face).into_any_element()],
        );

        let ai = kit::switch("ai-colours", self.look.ai == Some(true), self.look.ai.is_some() && !self.look.ai_busy, t("settings.aiColours.tip"), {
            let this = cx.weak_entity();
            move |on, _, cx| {
                let _ = this.update(cx, |p, cx| p.set_ai_colours(on, cx));
            }
        });
        let advanced = kit::fold(
            "fold-ai-colours",
            t("settings.advanced"),
            t("settings.g.aiColours"),
            self.folds.contains("ai-colours"),
            self.fold_toggle("ai-colours", cx),
            vec![kit::line(t("settings.aiColours"), t("settings.aiColours.hint"), ai).into_any_element()],
        );
        vec![
            (10, colours.into_any_element()),
            (20, mascot(cx).into_any_element()),
            (30, interface.into_any_element()),
            (40, self.terminal_text().into_any_element()),
            (50, advanced.into_any_element()),
        ]
    }

    fn terminal_text(&self) -> Div {
        let (size, family, picked) = (TerminalSize::current(), fonts::current(), TerminalFont::picked());
        let note = if !picked.is_empty() && picked != family { tp("fonts.missing", &[("family", &picked), ("current", &family)]) } else { t("fonts.note") };
        let keys = Shortcuts::default();
        let (big, small) = (keys.label(&keys.combo("biggerText")), keys.label(&keys.combo("smallerText")));
        let hint = if big.is_empty() || small.is_empty() { t("fonts.hint") } else { tp("fonts.keyHint", &[("big", &big), ("small", &small)]) };
        let step = |id: &'static str, sign: &'static str, by: f64, name: &str| {
            let able = TerminalSize::RANGE.contains(&(size + by));
            div()
                .id(id)
                .flex()
                .items_center()
                .justify_center()
                .w(u(33.6))
                .h(u(32.0))
                .map(|d| if by < 0.0 { d.rounded_l(u(6.0)) } else { d.rounded_r(u(6.0)) })
                .role(Role::Button)
                .aria_label(t(name))
                .tooltip(orbiterm_ui::tip(t(name)))
                .text_color(c(hand::either("accent-soft", "txt2")))
                .text_size(u(17.6))
                .line_height(relative(1.0))
                .map(|d| {
                    if !able {
                        return d.opacity(0.4);
                    }
                    d.cursor(shape::pointer())
                        .tab_index(0)
                        .hover(|s| if hand::own() { s.as_key_over() } else { s.bg(c("accent")).text_color(c("ink")) })
                        .focus_visible(|s| s.bg(hand::touch(0.3)))
                        .on_click(move |_, _, cx| {
                            TerminalSize::set(size + by);
                            terminal_changed(cx);
                        })
                })
                .child(sign)
        };
        let stepper = div()
            .flex()
            .rounded(u(7.0))
            .border_1()
            .border_color(hand::rim(0.45))
            .when(hand::own(), |d| d.border_0())
            .font_family(mono())
            .child(step("size-less", "\u{2212}", -1.0, "fonts.smaller"))
            .child(div().min_w(u(64.0)).map(|d| if hand::own() { d.border_1().border_color(line()).as_field() } else { d.border_x_1().border_color(hand::rim(0.25)) }).flex().items_center().justify_center().text_color(c(hand::either("hi", "sky"))).font_weight(FontWeight::SEMIBOLD).text_size(u(13.0)).child(tp("fonts.size", &[("n", &size.to_string())])))
            .child(step("size-more", "+", 1.0, "fonts.bigger"));
        // A line of a terminal, in the font and at the size the terminals draw it.
        let points = size as f32;
        let demo = div()
            .mt(u(2.0))
            .mb(u(14.0))
            .px(u(12.0))
            .py(u(10.0))
            .rounded(u(8.0))
            .border_1()
            .border_color(hand::rim(0.22))
            .bg(c("code-bg"))
            .when(hand::own(), |d| d.bg(transparent_black()).border_dashed().border_color(hair()))
            .text_color(c("code-fg"))
            .font_family(SharedString::from(if term::has_font(&family) { term::drawn_as(&family).to_owned() } else { term::terminal_font() }))
            .text_size(cpx(points))
            .line_height(relative(1.35))
            .whitespace_nowrap()
            .overflow_hidden()
            .flex()
            .items_center()
            .child(div().text_color(c("a2")).child("\u{276f} "))
            .child("claude ")
            .child(div().text_color(c("a3")).child("\"make the login page faster\""))
            .child(div().ml(cpx(points * 1.6)).text_color(c("dim")).child("0O 1lI {}"));
        kit::group(
            t("settings.g.termText"),
            vec![
                kit::line(t("settings.font"), note, self.look.font.clone()).into_any_element(),
                div().child(kit::line(t("settings.size"), hint, stepper)).child(demo).into_any_element(),
            ],
        )
    }
}

//! Settings > Appearance: the theme, the companion, the interface's text, the terminals' text and the AIs' colours.

use crate::page::SettingsPage;
use crate::{Changed, MascotAsset, host, kit};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{i18n, prefs, t, themes, tp};
use orbiterm_model::aicolors;
use orbiterm_model::termlook::TerminalFont;
use orbiterm_term::settings as term;
use orbiterm_ui::controls::{Look, Picked, Select, button, meter, segments, switch};
use orbiterm_ui::{c, ca, em, hair, layer, shape};

pub const UI_SCALES: [f64; 4] = [1.0, 1.1, 1.25, 1.4];
const MONO_FAMILIES: [&str; 22] = [
    "SF Mono", "Menlo", "Monaco", "JetBrains Mono", "Fira Code", "Cascadia Mono", "Cascadia Code", "MesloLGS NF", "CaskaydiaCove Nerd Font", "Hack",
    "Source Code Pro", "IBM Plex Mono", "Consolas", "Courier New", "Andale Mono", "Roboto Mono", "Ubuntu Mono", "Iosevka", "Geist Mono", "Inconsolata",
    "Fira Mono", "DejaVu Sans Mono",
];

pub struct State {
    font: Entity<Select>,
    _subs: Vec<Subscription>,
}

impl State {
    pub fn new(_: &mut Window, cx: &mut Context<SettingsPage>) -> Self {
        let font = cx.new(|_| Select::new(font_options(), TerminalFont::picked(), t("settings.font")));
        let sub = cx.subscribe(&font, |_, _, Picked(family): &Picked, cx| pick_font(family.as_ref(), cx));
        State { font, _subs: vec![sub] }
    }

    pub fn language_changed(&mut self, cx: &mut Context<SettingsPage>) {
        let now = TerminalFont::picked();
        self.font.update(cx, |s, cx| s.set(font_options(), now, cx));
    }
}

/// The picked family first ("as it is now"), then the monospace families this computer has.
fn font_options() -> Vec<(SharedString, SharedString)> {
    let now = TerminalFont::picked();
    let usual = TerminalFont::usual(None, &term::has_font);
    let mut out: Vec<(SharedString, SharedString)> = vec![("".into(), format!("{usual}{}", t("fonts.asInIterm").trim_end_matches(|c: char| c == ' ')).replace(&t("fonts.asInIterm"), "").into())];
    out[0].1 = if cfg!(target_os = "macos") && orbiterm_model::termlook::ITermLook::current().is_some() { format!("{usual}{}", t("fonts.asInIterm")).into() } else { usual.clone().into() };
    for f in MONO_FAMILIES.iter().filter(|f| term::has_font(f) && **f != usual) {
        out.push(((*f).into(), (*f).into()));
    }
    if !now.is_empty() && !out.iter().any(|(id, _)| *id == now) {
        out.push((now.clone().into(), now.into()));
    }
    out
}

fn pick_font(family: &str, cx: &mut App) {
    let family = (!family.is_empty()).then_some(family);
    if !TerminalFont::set(family, &term::has_font) {
        layer::toast_error(t("settings.toast.failed"), cx);
        return;
    }
    apply_terminal(cx);
}

/// The terminals take the font and size at once; the app is told too (it reads the cursor from the iTerm profile).
fn apply_terminal(cx: &mut App) {
    let family = TerminalFont::current(None, &term::has_font);
    let size = terminal_size();
    let now = (*term::get()).clone();
    term::set(term::Settings { font_family: if term::has_font(&family) { family } else { now.font_family.clone() }, font_size: size, ..now });
    host(cx).terminal_look_changed(cx);
    crate::changed(Changed::TerminalLook, cx);
}

pub fn terminal_size() -> f32 {
    prefs::number("terminalFontSize").filter(|s| *s >= 9.0).map_or_else(|| term::get().font_size, |s| s as f32).clamp(9.0, 24.0)
}

fn set_terminal_size(n: f32, cx: &mut App) {
    prefs::set("terminalFontSize", f64::from(n.clamp(9.0, 24.0)));
    apply_terminal(cx);
}

/// Viktoria's rows: the download, the switch, Mischief and the credit. Also on the Themes page.
pub fn mascot_rows(cx: &App) -> Vec<AnyElement> {
    let asset = host(cx).mascot_asset();
    let on = prefs::bool("mascotEnabled", false);
    let level = prefs::number("mascotMischief").map_or(3, |n| n as i64).clamp(0, 3);
    let slot: AnyElement = match asset {
        MascotAsset::Ready => switch("mascot-on", on, t("settings.mascot.show"), |on, _, cx| {
            prefs::set("mascotEnabled", on);
            crate::changed(Changed::Pref("mascotEnabled"), cx);
        })
        .into_any_element(),
        MascotAsset::None | MascotAsset::Failed => div()
            .flex()
            .items_center()
            .gap(em(0.8))
            .when(asset == MascotAsset::Failed, |d| d.child(div().text_color(c("red")).child(t("cloud.mascot.failed"))))
            .child(
                button("mascot-get", if asset == MascotAsset::Failed { t("common.retry") } else { tp("cloud.mascot.get", &[("mb", "34")]) }, Look::Plain)
                    .on_click(|_, _, cx| {
                        host(cx).mascot_get(cx);
                        crate::changed(Changed::Pref("mascotAsset"), cx);
                    }),
            )
            .into_any_element(),
        MascotAsset::Downloading { got, total } => {
            let share = if total > 0 { got as f32 / total as f32 } else { 0.0 };
            div()
                .flex()
                .items_center()
                .gap(em(0.8))
                .child(div().w(em(10.0)).child(meter(share, c("accent"))))
                .child(div().text_color(c("txt3")).child(format!("{} / {} MB", got / 1_048_576, if total > 0 { total / 1_048_576 } else { 34 })))
                .child(orbiterm_ui::icon_button("mascot-cancel", orbiterm_ui::icons::CLOSE, t("cloud.mascot.cancel")).on_click(|_, _, cx| {
                    host(cx).mascot_cancel(cx);
                    crate::changed(Changed::Pref("mascotAsset"), cx);
                }))
                .into_any_element()
        }
    };
    let mut rows = vec![kit::line("Viktoria", t("settings.mascot.hint"), slot).into_any_element()];
    if on && asset == MascotAsset::Ready {
        let names: Vec<(i64, SharedString)> = (0..4).map(|i| (i, t(&format!("settings.mischief.{i}")).into())).collect();
        rows.push(
            kit::line(
                t("settings.mascot.mischief"),
                t("settings.mascot.mischiefHint"),
                segments("mischief", &level, &names, |n, _, cx| {
                    prefs::set("mascotMischief", *n);
                    crate::changed(Changed::Pref("mascotMischief"), cx);
                }),
            )
            .into_any_element(),
        );
        rows.push(
            kit::line(
                "",
                "",
                button("mascot-remove", tp("settings.mascot.remove", &[("size", "34 MB")]), Look::Quiet).on_click(|_, window, cx| {
                    orbiterm_ui::ask::confirm(t("settings.mascot.remove").replace(" ({size})", ""), "", t("common.remove"), window, cx, |_, cx| {
                        host(cx).mascot_remove(cx);
                        crate::changed(Changed::Pref("mascotAsset"), cx);
                    });
                }),
            )
            .into_any_element(),
        );
        rows.push(kit::note("Model: Mei Sakuraniwa \u{a9} ProjectCorelinjp").into_any_element());
    }
    rows
}

impl SettingsPage {
    pub(crate) fn appearance(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Vec<(i32, AnyElement)> {
        let theme = themes::chosen();
        let mut out: Vec<(i32, AnyElement)> = Vec::new();

        // The colours.
        out.push((
            10,
            kit::group(
                t("settings.g.colours"),
                vec![
                    kit::line(
                        t("settings.theme"),
                        t("settings.theme.hint"),
                        div()
                            .flex()
                            .items_center()
                            .gap(em(1.0))
                            .child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).child(theme.spec.name.clone()))
                            .child(button("theme-change", t("settings.theme.change"), Look::Plain).on_click(|_, window, cx| crate::open_themes(window, cx))),
                    )
                    .into_any_element(),
                ],
            )
            .into_any_element(),
        ));

        // The companion.
        out.push((20, kit::group(t("settings.g.mascot"), mascot_rows(cx)).into_any_element()));

        // The text of the interface.
        let scale = prefs::number("uiScale").filter(|s| UI_SCALES.contains(s)).unwrap_or(1.0);
        let sizes: Vec<(u32, SharedString)> = UI_SCALES.iter().map(|s| ((s * 100.0).round() as u32, format!("{}%", (s * 100.0).round() as u32).into())).collect();
        let now = (scale * 100.0).round() as u32;
        let font_now = prefs::string("uiFont").filter(|f| ["system", "rounded"].contains(&f.as_str())).unwrap_or_else(|| "mono".into());
        let fonts = ["mono", "system", "rounded"];
        let font_pick = div().flex().flex_none().p(em(0.15)).rounded(em(0.4)).border_1().border_color(hair()).bg(black().opacity(0.22)).children(fonts.iter().map(|f| {
            let on = *f == font_now;
            let name: String = (*f).to_owned();
            div()
                .id(SharedString::from(format!("ui-font-{f}")))
                .px(em(0.8))
                .py(em(0.25))
                .rounded(em(0.3))
                .cursor_pointer()
                .whitespace_nowrap()
                .font_family(shape::family_of(f))
                .aria_label(name.clone())
                .map(|d| if on { d.bg(ca("accent", 0.26)).text_color(c("hi")).font_weight(FontWeight::SEMIBOLD) } else { d.text_color(c("txt3")).hover(|s| s.text_color(c("hi"))) })
                .child(name)
                .on_click(move |_, _, cx| {
                    if *f == "mono" { prefs::remove("uiFont") } else { prefs::set("uiFont", *f) }
                    crate::changed(Changed::InterfaceFont, cx);
                })
        }));
        out.push((
            30,
            kit::group(
                t("settings.g.dashText"),
                vec![
                    kit::line(
                        t("settings.size"),
                        t("settings.dashSize.hint"),
                        segments("ui-size", &now, &sizes, |p, _, cx| {
                            let scale = f64::from(*p) / 100.0;
                            if scale == 1.0 { prefs::remove("uiScale") } else { prefs::set("uiScale", scale) }
                            crate::changed(Changed::InterfaceSize, cx);
                        }),
                    )
                    .into_any_element(),
                    kit::line(t("settings.font"), t("settings.dashFont.hint"), font_pick).into_any_element(),
                ],
            )
            .into_any_element(),
        ));

        // The text of the terminals.
        let size = terminal_size();
        let family = TerminalFont::current(None, &term::has_font);
        let missing = {
            let picked = TerminalFont::picked();
            (!picked.is_empty() && !term::has_font(&picked)).then(|| tp("fonts.missing", &[("family", &picked), ("current", &family)]))
        };
        let stepper = div()
            .flex()
            .items_center()
            .gap(em(0.5))
            .child(button("size-less", "\u{2212}", Look::Plain).aria_label(t("fonts.smaller")).on_click(move |_, _, cx| set_terminal_size(size - 1.0, cx)))
            .child(div().min_w(em(4.5)).flex().justify_center().text_color(c("hi")).child(tp("fonts.size", &[("n", &format!("{size:.0}"))])))
            .child(button("size-more", "+", Look::Plain).aria_label(t("fonts.bigger")).on_click(move |_, _, cx| set_terminal_size(size + 1.0, cx)));
        let (big, small) = if cfg!(target_os = "macos") { ("\u{2318}+", "\u{2318}\u{2212}") } else { ("Ctrl+", "Ctrl\u{2212}") };
        let demo = div()
            .my(em(0.6))
            .px(em(1.0))
            .py(em(0.8))
            .rounded(em(0.5))
            .border_1()
            .border_color(hair())
            .bg(c("code-bg"))
            .text_color(c("code-fg"))
            .font_family(SharedString::from(family.clone()))
            .text_size(px(size))
            .whitespace_nowrap()
            .overflow_hidden()
            .flex()
            .child(div().text_color(c("a2")).child("\u{276f} "))
            .child("claude ")
            .child(div().text_color(c("a3")).child("\"make the login page faster\""))
            .child("  0O 1lI {}")
            .child(div().ml(px(2.0)).w(px(size * 0.6)).h(px(size * 1.2)).bg(c("code-cursor")));
        let ai_on = aicolors::is_on();
        let folds = self.folds.contains("ai-colours");
        out.push((
            40,
            kit::group(
                t("settings.g.termText"),
                vec![
                    kit::line(t("settings.font"), format!("{}{}", t("settings.termFont.hint"), missing.map(|m| format!(" \u{b7} {m}")).unwrap_or_default()), div().min_w(em(14.0)).child(self.look.font.clone())).into_any_element(),
                    kit::line(t("settings.size"), format!("{} \u{b7} {}", t("fonts.hint"), tp("fonts.keyHint", &[("big", big), ("small", small)])), stepper).into_any_element(),
                    div().child(demo).into_any_element(),
                ],
            )
            .into_any_element(),
        ));
        out.push((
            50,
            kit::fold(
                "fold-ai-colours",
                t("settings.advanced"),
                t("settings.g.aiColours"),
                folds,
                self.fold_toggle("ai-colours", cx),
                vec![kit::group(
                    t("settings.g.aiColours"),
                    vec![
                        kit::line(
                            t("settings.aiColours"),
                            t("settings.aiColours.hint"),
                            switch("ai-colours", ai_on, t("settings.aiColours.tip"), |on, _, cx| {
                                if let Err(e) = aicolors::set(on) {
                                    tracing::warn!("AI colours: {e:#}");
                                    layer::toast_error(t("settings.toast.failed"), cx);
                                }
                                crate::changed(Changed::Pref("aiColors"), cx);
                            }),
                        )
                        .into_any_element(),
                    ],
                )
                .into_any_element()],
            )
            .into_any_element(),
        ));
        let _ = i18n::lang();
        out
    }
}

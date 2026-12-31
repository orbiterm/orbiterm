//! The account of a terminal as its head shows it: the chip with what matters of it now, and the disc with its letter.

use super::{Accounts, near, open_menu};
use crate::head::Facts;
use crate::marks::{self, cut};
use crate::ui::scope::cpx;
use crate::ui::{self, c, ease, hand, menu, one_line, shape, sysmono};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{now_ms, t};
use orbiterm_model::acct_chat::{AcctChipState, AcctMark};
use std::time::Duration;

/// How long the ring round the chip goes out after a switch (Windows' `ac-flash`).
const FLASH: Duration = Duration::from_millis(900);

fn color(m: &AcctMark) -> Hsla {
    let (r, g, b) = m.rgb();
    // The Mac app gives it to AppKit in its old "calibrated" colours, a shade lighter than the same numbers on a page.
    #[cfg(target_os = "macos")]
    let (r, g, b) = crate::native::calibrated(r, g, b);
    rgb(u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)).into()
}

/// The account's letter on its colour; in the two themes with a hand of their own in a square of its colour.
fn circle(m: &AcctMark, side: f32, letter: f32, ink: Hsla) -> Div {
    let (ground, ink, letter) = if hand::own() { (transparent_black(), color(m), letter.min(9.0)) } else { (color(m), ink, letter) };
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(cpx(side))
        .rounded_full()
        .bg(ground)
        .when(hand::own(), |d| d.border(cpx(1.0)).border_color(ink))
        .font_family(shape::system())
        .text_size(cpx(letter))
        .line_height(relative(1.0))
        .font_weight(FontWeight::EXTRA_BOLD)
        .text_color(ink)
        .child(m.initial.clone())
}

/// The account as a small disc, so many points wide, with a dark line: within its edge on the Mac, round it on Windows.
pub(crate) fn disc(m: &AcctMark, side: f32) -> Div {
    let (letter, ink, out) = if cfg!(windows) { (side * 8.5 / 14.0, rgb(0x180e07).into(), -1.0) } else { (side * 0.6, c("ink"), 0.0) };
    let round = circle(m, side, letter, ink);
    if hand::own() { round } else { round.child(div().absolute().inset(cpx(out)).rounded_full().border(cpx(1.0)).border_color(black().opacity(0.35))) }
}

/// The one of a tab and of a pane's bar. The Mac has a picture there, without the line and a little smaller than its place.
pub(crate) fn tab_disc(m: &AcctMark, place: f32) -> Div {
    if cfg!(windows) {
        return disc(m, place);
    }
    let picture = place / 16.0;
    div().flex().flex_none().items_center().justify_center().size(cpx(place)).child(circle(m, 15.0 * picture, 9.5 * picture, rgb(0x190700).into()))
}

/// The account of a terminal, while there are several.
pub fn mark(session: &str, cx: &App) -> Option<AcctMark> {
    Some(cx.try_global::<Accounts>()?.0.get(session)?.chip.as_ref()?.mark.clone())
}

/// About how much of the head a chip that isn't narrow takes, in points: more while it says something after the name.
pub fn chip_room(session: &str, cx: &App) -> f32 {
    let Some(state) = cx.try_global::<Accounts>().and_then(|a| a.0.get(session)?.chip.as_ref()) else { return 0.0 };
    let told = if state.pending.is_some() { 156.0 } else if state.out || state.low_number().is_some() { 44.0 } else { 0.0 };
    54.0 + 6.8 * state.mark.label.chars().count() as f32 + told
}

/// The chip in a terminal's head. `narrow`: only its disc.
pub fn chip(f: &Facts, narrow: bool, cx: &mut App) -> Option<AnyElement> {
    let hud = cx.try_global::<Accounts>()?.0.get(&f.session)?;
    let (state, went_at) = (hud.chip.clone()?, hud.went_at);
    let (hue, red, name) = (color(&state.mark), c("red"), f.session.clone());
    let place = menu::ButtonPlace::default();
    let under = place.clone();
    let (edge, ground) = if state.out { (red.opacity(0.7), red.opacity(0.1)) } else { (hue.opacity(0.55), hue.opacity(0.1)) };
    let own = hand::own();
    let help = if cfg!(windows) { state.spoken() } else { t("claudeAccounts.chip.help") };
    let widest = f.width * ui::TEXT * 0.46;
    // The line is part of the padding on the Mac, beside it on Windows.
    let (left, right) = if cfg!(windows) { (3.0, 6.0) } else { (2.0, if narrow { 4.0 } else { 6.0 }) };
    let chip = div()
        .id(ElementId::from(SharedString::from(format!("acct-{name}"))))
        .relative()
        .child(place.mark())
        .flex()
        .flex_none()
        .items_center()
        .gap(cpx(5.0))
        .h(cpx(if cfg!(windows) { 20.0 } else { 22.0 }))
        .max_w(cpx(widest))
        .overflow_hidden()
        .pl(cpx(left))
        .pr(cpx(right))
        .rounded_full()
        .border(cpx(1.0))
        .map(|d| if own { d.border_color(transparent_black()).hover(|s| s.bg(hand::touch(0.0))) } else { d.border_color(edge).bg(ground) })
        .when(!own && state.pending.is_some(), |d| d.border_dashed())
        // The Mac's stays red while the limit is reached.
        .when(!own && (cfg!(windows) || !state.out), |d| d.hover(move |s| s.bg(hue.opacity(0.2)).border_color(hue)))
        .cursor_pointer()
        .whitespace_nowrap()
        .font_family(sysmono())
        .text_size(cpx(if cfg!(windows) { 10.5 } else { 11.0 }))
        .aria_label(SharedString::from(state.spoken()))
        .tooltip(ui::tip(help))
        .on_click(move |ev, window, cx| {
            cx.stop_propagation();
            open_menu(&name, if cfg!(windows) { under.below(px(2.0)) } else { near(ev.position()) }, window, cx);
        })
        .child(disc(&state.mark, if cfg!(windows) { 14.0 } else { 16.0 }))
        .when(!narrow, |d| d.child(one_line(state.mark.label.clone()).text_color(hue).font_weight(FontWeight::SEMIBOLD)))
        .children(words(&state, hue, narrow))
        .child(marks::DOWN.draw(cut(8.0, FontWeight::BOLD, 8.0, 1.5), if cfg!(windows) { hue } else { hue.opacity(0.85) }))
        .when(own, |d| d.child(marks::edge(0.0, edge)));
    if !cfg!(windows) || now_ms() - went_at >= FLASH.as_secs_f64() * 1000.0 {
        return Some(chip.into_any_element());
    }
    let ring = move |k: f32| BoxShadow { color: hue.opacity(0.6 * (1.0 - k)), offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: cpx(8.0 * k), inset: false };
    Some(chip.with_animation(("flash", went_at as u64 as usize), Animation::new(FLASH).with_easing(ease::ease_out), move |d, k| d.shadow(vec![ring(k)])).into_any_element())
}

/// What follows the account's name: the one it is to be, that its limit is reached, or how little is left. A narrow chip on the Mac
/// still says that a switch waits.
fn words(state: &AcctChipState, hue: Hsla, narrow: bool) -> Vec<AnyElement> {
    let windows = cfg!(windows);
    if narrow {
        let waits = state.pending.as_ref().filter(|_| !windows);
        return waits.map_or_else(Vec::new, |to| vec![marks::CLOCK.draw(cut(10.0, FontWeight::NORMAL, 0.0, 0.0), color(to)).into_any_element(), disc(to, 12.0).into_any_element()]);
    }
    let line = |strength: f32| div().flex_none().w(cpx(1.0)).h(cpx(if windows { 10.0 } else { 12.0 })).bg(if hand::own() { ui::line() } else { hue.opacity(strength) }).into_any_element();
    if let Some(to) = &state.pending {
        let (ink, late) = if windows { (c("txt2"), c("txt2")) } else { (c("txt"), hand::either(white().opacity(0.55), c("txt3"))) };
        let next = div().flex().flex_none().items_center().gap(cpx(if windows { 4.0 } else { 5.0 })).when(windows, |d| d.font_weight(FontWeight::MEDIUM)).when(!windows, |d| d.font_family(shape::system()));
        let next = next
            .child(marks::CLOCK.draw(cut(11.0, FontWeight::NORMAL, 11.0, 1.4), color(to)))
            .child(div().text_color(ink).child("\u{2192}"))
            .child(disc(to, 14.0))
            .child(div().text_color(late).font_weight(FontWeight::MEDIUM).child(t("claudeAccounts.chip.after")));
        return vec![line(if windows { 0.35 } else { 0.4 }), next.into_any_element()];
    }
    let said = if state.out { Some(t("claudeAccounts.chip.limit")) } else { state.low_number().map(|n| format!("{n}%")) };
    said.map_or_else(Vec::new, |s| vec![line(0.35), div().flex_none().text_color(c("red")).font_weight(FontWeight::BOLD).child(s).into_any_element()])
}

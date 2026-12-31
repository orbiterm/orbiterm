//! The strips over the attack's show (attack.css): LOCKED ON, LOCK LOST, DANGER, and the plate of your own hit.

use crate::attack::{BANNER_MS, Danger, HIT_PLATE_MS, LOST_MS, Plate, Run, STRIP_MS, Stage};
use crate::model::Moments;
use crate::ease::{along, bezier};
use crate::screen::bars;
use crate::words::{Look, Pose, Shade, Shelf};
use crate::{hex, rgb, sans};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::pictures;
use orbiterm_ui::shape::spaced;
use orbiterm_ui::person::{Mark, admin_mark};
use orbiterm_ui::tagged::{Tone, pieces, plain};
use orbiterm_ui::{c, hair, line};

const RETICLE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"><path d="M3 8V3h5M16 3h5v5M21 16v5h-5M8 21H3v-5"/><circle cx="12" cy="12" r="1.6" fill="black" stroke="none"/></svg>"#;
/// The strips begin to leave this long before their end.
const LEAVE_MS: f32 = 380.0;
const HOT: u32 = 0xff6a1a;
const AMBER: u32 = 0xffb020;
const CREAM: u32 = 0xfff1de;

/// The strip there is now, in its place on a screen of this size.
pub fn strip(moments: &Entity<Moments>, shelf: &mut Shelf, window: &Window, cx: &mut App) -> Option<Div> {
    let (run, banner, plate) = {
        let a = &moments.read(cx).attacks;
        (a.run.clone(), a.danger.clone(), a.plate.clone())
    };
    let calm = cx.reduce_motion();
    let screen = window.viewport_size();
    let (w, h) = (screen.width.as_f32(), screen.height.as_f32());
    if hand::own() {
        return typed(banner, run, plate, (w, h), calm, cx);
    }
    if let Some(d) = banner {
        return Some(danger(&d, w, h, calm, shelf, window));
    }
    if let Some(r) = run.filter(|r| !r.held && (r.stage == Stage::Lost || r.began.elapsed().as_millis() < STRIP_MS as u128)) {
        return Some(lock(&r, w, h, calm));
    }
    plate.map(|p| hit(&p, w, h, calm, cx))
}

/// A strip at this height, so much aside and so clear.
fn put(strip: impl IntoElement + Styled, shown: f32, x: f32, y: f32) -> Div {
    div().absolute().top(px(y)).left(px(x)).w_full().flex().justify_center().child(strip.opacity(shown))
}

/// How a strip comes and goes, from its time so far and how long it stays: its opacity, how far aside it is, its size, how much of
/// it has left. `jolt`: it comes with one, this long, past its place and back; the others slide in. `calm`: it only fades.
fn moves(ms: f32, long: f32, jolt: Option<f32>, calm: bool) -> (f32, f32, f32, f32) {
    let out = bezier(0.42, 0.0, 1.0, 1.0, ((ms - (long - LEAVE_MS)) / 360.0).clamp(0.0, 1.0));
    let (shown, x, k) = match jolt {
        _ if calm => ((ms / 200.0).min(1.0), 0.0, 1.0),
        None => {
            let e = bezier(0.0, 0.0, 0.58, 1.0, (ms / 180.0).min(1.0));
            (e, -24.0 * (1.0 - e), 1.0)
        }
        Some(whole) => {
            let p = (ms / whole).min(1.0);
            let step = |p: f32| bezier(0.2, 1.5, 0.4, 1.0, p);
            if p < 0.6 {
                let e = step(p / 0.6);
                (e.min(1.0), -40.0 + 46.0 * e, 1.25 - 0.27 * e)
            } else {
                let e = step((p - 0.6) / 0.4);
                (1.0, 6.0 - 6.0 * e, 0.98 + 0.02 * e)
            }
        }
    };
    (shown * (1.0 - out), x, k, out)
}

/// "X fired at you", with the alarm's pulse.
fn danger(d: &Danger, w: f32, h: f32, calm: bool, shelf: &mut Shelf, window: &Window) -> Div {
    let ms = d.t0.elapsed().as_secs_f32() * 1000.0;
    let (shown, x, k, out) = moves(ms, BANNER_MS as f32, Some(340.0), calm);
    let k = k * (1.0 - 0.03 * out);
    let z = |v: f32| px(v * k);
    // A pulse and a blink on each of the alarm's three whoops.
    let whoop = (!calm && (120.0..1740.0).contains(&ms)).then(|| ((ms - 120.0) % 540.0) / 540.0);
    let pulse = whoop.map_or(0.0, |p| along(&[(0.0, 0.0), (0.45, 1.0), (1.0, 0.0)], p));
    let sign = if whoop.is_some_and(|p| p >= 0.5) { 0.25 } else { 1.0 };
    let line = warm([106.0, 26.0], [192.0, 74.0], pulse);
    let taunt = "hahaha yowai mo";
    let who = pieces(&t("attack.danger.who"), &[("name", &d.name)]).into_iter().map(|(text, tone)| {
        spaced(&text, 0.02).when(tone == Tone::Bold, |d| d.text_color(hex(0xffd9a8)).font_weight(FontWeight::EXTRA_BOLD))
    });
    // The big letters with their light, and the dark edge under them.
    let mut big = |place, text: String| {
        let shades = || vec![Shade::new(18.0, rgb(255, 140, 20).opacity(0.75)), Shade { down: 2.0, blur: 0.0, color: black().opacity(0.6) }];
        let look = || Look { family: sans(), size: 46.0, weight: FontWeight::BLACK, apart: 0.2, tall: 1.0, shades: shades(), blur: 0.0, fine: 1.0 };
        let words = shelf.words(("danger", place), &[(text, hex(AMBER))], look, 46.0, window);
        let (wide, tall) = (words.size.width, words.size.height);
        let pose = Pose { scale: k, shift: point(wide, tall) * ((k - 1.0) / 2.0), ..Pose::default() };
        div().relative().flex_none().w(wide * k).h(tall * k).child(words.lights(pose)).child(words.letters(pose))
    };
    let ring = warm([150.0, 40.0], [190.0, 70.0], pulse).opacity(0.35 + 0.45 * pulse);
    let light = warm([96.0, 20.0], [120.0, 20.0], pulse).opacity(0.55 + 0.35 * pulse);
    let banner = plate(k, 2.0, line, ring, (light, 34.0 + 20.0 * pulse), [12.0, 40.0, 0.65], true)
        .id("danger")
        .min_w(z(540.0f32.min(w * 0.86)))
        .max_w(px(w * 0.92))
        .aria_label(format!("{} {taunt}", tp("attack.danger.aria", &[("name", &d.name)])))
        .child(
            div()
                .relative()
                .flex_1()
                .min_w_0()
                .mx(z(30.0))
                .pt(z(14.0))
                .px(z(30.0))
                .pb(z(16.0))
                .flex()
                .flex_col()
                .items_center()
                .child(
                    div()
                        .flex()
                        .pl(z(11.2))
                        .child(big(0, "\u{26A0}".into()).mr(z(10.9)).opacity(sign))
                        .child(big(1, t("attack.danger"))),
                )
                .child(div().mt(z(8.0)).flex().justify_center().w_full().overflow_hidden().whitespace_nowrap().text_size(z(17.0)).line_height(relative(1.25)).font_weight(FontWeight::SEMIBOLD).text_color(hex(CREAM)).children(d.admin.then(|| admin_mark(Mark::Danger).mt(z(6.6)))).children(who))
                .child(div().mt(z(4.0)).text_size(z(15.0)).line_height(relative(1.25)).font_weight(FontWeight::BOLD).italic().text_color(hex(AMBER)).child(spaced(&format!("\u{201c}{taunt}\u{201d}"), 0.02))),
        );
    put(banner, shown, x, h * 0.12 + 64.0 * (1.0 - k) - 14.0 * out)
}

/// LOCKED ON, or LOCK LOST.
fn lock(r: &Run, w: f32, h: f32, calm: bool) -> Div {
    let lost = r.stage == Stage::Lost;
    let ms = if lost { r.t0 } else { r.began }.elapsed().as_secs_f32() * 1000.0;
    let (shown, x, _, out) = moves(ms, if lost { LOST_MS } else { STRIP_MS } as f32, None, calm);
    let k = 1.0 - 0.03 * out;
    let z = |v: f32| px(v * k);
    let pulse = if calm || lost { 0.0 } else { 0.5 - 0.5 * ((ms - 180.0).max(0.0) / 1000.0 * std::f32::consts::TAU).cos() };
    let (text, aria) = if lost { ("attack.lost", "attack.lost.aria") } else { ("attack.lock", "attack.lock.aria") };
    let ring = warm([150.0, 40.0], [190.0, 70.0], pulse).opacity(0.3 + 0.25 * pulse);
    let light = warm([96.0, 20.0], [120.0, 20.0], pulse).opacity(0.4 + 0.2 * pulse);
    let strip = plate(k, 2.0, hex(HOT), ring, (light, 22.0 + 10.0 * pulse), [10.0, 30.0, 0.6], false)
        .id("lock")
        .min_w(z(430.0f32.min(w * 0.86)))
        .gap(z(12.0))
        .pl(z(30.0))
        .pr(z(28.0))
        .pt(z(8.0))
        .pb(z(9.0))
        .aria_label(t(aria))
        .child(orbiterm_ui::icon(RETICLE, 26.0 / 12.5, hex(AMBER)).size(z(26.0)).relative().flex_none())
        .child(
            div()
                .relative()
                .ml(z(5.6))
                .text_size(z(28.0))
                .line_height(z(28.0))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(hex(if lost { 0xffd9a8 } else { AMBER }))
                .child(edge(&t(text), 0.2, 2.0 * k))
                .child(spaced(&t(text), 0.2)),
        );
    put(strip, shown, x, h * 0.12 + 22.5 * (1.0 - k) - 14.0 * out)
}

/// The plate of your own hit.
fn hit(p: &Plate, w: f32, h: f32, calm: bool, cx: &mut App) -> Div {
    let ms = p.t0.elapsed().as_secs_f32() * 1000.0;
    let (shown, x, k, _) = moves(ms, HIT_PLATE_MS as f32, Some(280.0), calm);
    let z = |v: f32| px(v * k);
    let photo = p.avatar.as_deref().filter(|a| a.starts_with("http")).and_then(|a| pictures::picture(a, 72, cx));
    let name: String = p.name.chars().take(40).collect();
    let strip = plate(k, 1.0, hex(HOT), transparent_black(), (hex(0xff6014).opacity(0.35), 18.0), [8.0, 22.0, 0.55], false)
        .id("hit")
        .gap(z(10.0))
        .max_w(px(w * 0.86))
        .pt(z(8.0))
        .pr(z(19.0))
        .pb(z(9.0))
        .pl(z(15.0))
        .aria_label(plain(&t("attack.hitToast"), &[("name", &name)]))
        .children(photo.map(|p| img(p).relative().size(z(24.0)).rounded(z(2.0)).object_fit(ObjectFit::Cover)))
        .child(svg().data(crate::strike::CROSS.as_bytes()).relative().top(z(0.5)).mx(z(1.0)).size(z(8.2)).flex_none().text_color(hex(AMBER)))
        .child(div().relative().text_size(z(16.0)).line_height(relative(1.0)).font_weight(FontWeight::EXTRA_BOLD).text_color(hex(AMBER)).child(spaced(&t("attack.hit"), 0.16)))
        .child(div().relative().min_w_0().truncate().text_size(z(15.0)).line_height(relative(1.2)).font_weight(FontWeight::SEMIBOLD).text_color(hex(CREAM)).child(name));
    put(strip, shown, x, h * 0.12 + 18.0 * (1.0 - k))
}

/// The same strips where the theme draws in its own hand: an alarm typed over the screen, coming in from the left in steps.
fn typed(banner: Option<Danger>, run: Option<Run>, plate: Option<Plate>, (w, h): (f32, f32), calm: bool, cx: &mut App) -> Option<Div> {
    let (warn, amber) = (c("warn"), c("amber"));
    let steps = |ms: f32, whole: f32, n: f32| if calm { (ms / 200.0).min(1.0) } else { (ms / whole * n).floor().clamp(0.0, n) / n };
    let show = |strip: Stateful<Div>, ms: f32, long: f32, come: f32| {
        let out = bezier(0.42, 0.0, 1.0, 1.0, ((ms - (long - LEAVE_MS)) / 360.0).clamp(0.0, 1.0));
        put(strip, come * (1.0 - out), if calm { 0.0 } else { -32.0 * (1.0 - come) }, h * 0.12 - 14.0 * out)
    };
    let strip = |id: &'static str, color: Hsla| div().id(id).relative().flex().items_center().font_family(orbiterm_ui::mono()).border_1().border_color(color).as_sheet(color);
    let bold = |text: &str, size: f32, apart: f32, color: Hsla| spaced(text, apart).text_size(px(size)).line_height(relative(1.1)).font_weight(FontWeight::BOLD).text_color(color);
    if let Some(d) = banner {
        let ms = d.t0.elapsed().as_secs_f32() * 1000.0;
        let taunt = "hahaha yowai mo";
        // Three whoops: its frame turns amber halfway through each.
        let whoop = !calm && (120.0..1740.0).contains(&ms) && (ms - 120.0) % 540.0 >= 270.0;
        let who = pieces(&t("attack.danger.who"), &[("name", &d.name)]).into_iter().map(|(text, tone)| div().when(tone == Tone::Bold, |d| d.text_color(c("hi")).font_weight(FontWeight::BOLD)).child(text));
        // The tape at its two ends, in half blocks.
        let tape = || div().flex_none().self_stretch().w(px(32.0)).bg(checkerboard(amber, 8.0));
        let words = div()
            .flex_1()
            .min_w_0()
            .py(px(14.0))
            .px(px(30.0))
            .flex()
            .flex_col()
            .items_center()
            .child(bold(&format!("\u{26A0}\u{fe0e} {}", t("attack.danger")), 38.0, 0.12, amber))
            .child(div().mt(px(8.0)).flex().justify_center().w_full().overflow_hidden().whitespace_nowrap().text_size(px(15.0)).line_height(px(20.0)).text_color(c("txt")).children(d.admin.then(|| admin_mark(Mark::Danger))).children(who))
            .child(div().mt(px(4.0)).text_size(px(14.0)).line_height(px(20.0)).text_color(warn).child(format!("\u{201c}{taunt}\u{201d}")));
        let strip = strip("danger", if whoop { amber } else { warn }).min_w(px(540.0f32.min(w * 0.86))).max_w(px(w * 0.92)).aria_label(format!("{} {taunt}", tp("attack.danger.aria", &[("name", &d.name)])));
        return Some(show(strip.child(tape()).child(words).child(tape()), ms, BANNER_MS as f32, steps(ms, 240.0, 4.0)));
    }
    if let Some(r) = run.filter(|r| !r.held && (r.stage == Stage::Lost || r.began.elapsed().as_millis() < STRIP_MS as u128)) {
        let lost = r.stage == Stage::Lost;
        let ms = if lost { r.t0 } else { r.began }.elapsed().as_secs_f32() * 1000.0;
        let (text, aria) = if lost { ("attack.lost", "attack.lost.aria") } else { ("attack.lock", "attack.lock.aria") };
        let (edge, ink) = if lost { (line(), c("txt2")) } else { (amber, amber) };
        let strip = strip("lock", edge).min_w(px(430.0f32.min(w * 0.86))).gap(px(12.0)).px(px(28.0)).py(px(10.0)).aria_label(t(aria));
        let strip = strip.child(orbiterm_ui::icon(RETICLE, 24.0 / 12.5, ink).size(px(24.0)).flex_none()).child(bold(&t(text), 22.0, 0.06, ink));
        return Some(show(strip, ms, if lost { LOST_MS } else { STRIP_MS } as f32, steps(ms, 180.0, 3.0)));
    }
    plate.map(|p| {
        let ms = p.t0.elapsed().as_secs_f32() * 1000.0;
        let photo = p.avatar.as_deref().filter(|a| a.starts_with("http")).and_then(|a| pictures::picture(a, 72, cx));
        let name: String = p.name.chars().take(40).collect();
        let strip = strip("hit", warn).gap(px(10.0)).max_w(px(w * 0.86)).py(px(9.0)).px(px(16.0)).aria_label(plain(&t("attack.hitToast"), &[("name", &name)]));
        let strip = strip
            .children(photo.map(|p| img(p).size(px(24.0)).border_1().border_color(hair()).object_fit(ObjectFit::Cover)))
            .child(svg().data(crate::strike::CROSS.as_bytes()).mx(px(1.0)).size(px(8.2)).flex_none().text_color(warn))
            .child(bold(&t("attack.hit"), 15.0, 0.08, amber))
            .child(div().min_w_0().truncate().text_size(px(14.0)).line_height(px(18.0)).text_color(c("txt")).child(name));
        show(strip, ms, HIT_PLATE_MS as f32, steps(ms, 180.0, 3.0))
    })
}

/// A warm colour on its way from one to the other: their green and blue, the red is full.
fn warm(from: [f32; 2], to: [f32; 2], k: f32) -> Hsla {
    let [g, b] = [0, 1].map(|i| (from[i] + (to[i] - from[i]) * k) / 255.0);
    Rgba { r: 1.0, g, b, a: 1.0 }.into()
}

/// The dark edge under big letters: the same letters a little lower, behind them.
fn edge(text: &str, by: f32, down: f32) -> Div {
    spaced(text, by).absolute().left_0().top(px(down)).text_color(black().opacity(0.6))
}

/// How far the slanted plates lean, for each point of their height.
const LEAN: f32 = 0.2126;

/// The light and the shadow round a slanted plate: they lean with it, and none is under it. A thin row at a time, each moved a
/// little against the last.
fn around(window: &mut Window, b: Bounds<Pixels>, shadows: &[BoxShadow]) {
    const ROW: Pixels = px(2.0);
    let reach = shadows.iter().map(|s| s.blur_radius * 1.5 + s.offset.y).fold(px(0.0), Pixels::max);
    // The rows end on whole pixels of the screen, else two of them share one; they meet the plate's own top and bottom.
    let scale = window.scale_factor();
    let whole = |y: Pixels| (y * scale).round() / scale;
    let (top, bottom) = (whole(b.top()), whole(b.bottom()));
    let mut y = whole(top - reach);
    while y < bottom + reach {
        let end = [top, bottom].into_iter().find(|e| y < *e && y + ROW > *e).unwrap_or(y + ROW);
        let moved = b + point((b.center().y - (y + end) / 2.0) * LEAN, px(0.0));
        let row = |from: Pixels, to: Pixels| ContentMask { bounds: Bounds::from_corners(point(from, y), point(to, end)) };
        let (left, right) = (b.left() - reach * 2.0, b.right() + reach * 2.0);
        let beside = y >= top && y < bottom;
        let rows = if beside { vec![row(left, moved.left()), row(moved.right(), right)] } else { vec![row(left, right)] };
        for mask in rows {
            window.with_content_mask(Some(mask), |window| window.paint_drop_shadows(moved, Corners::default(), shadows));
        }
        y = end;
    }
}

/// A slanted plate as CSS's skewX(-12deg) makes it, with its line, a fainter one round that, its light (colour, blur), its shadow
/// (how far down, blur, opacity) and stripes at its ends, `k` times its size.
fn plate(k: f32, line: f32, line_color: Hsla, ring: Hsla, light: (Hsla, f32), shadow: [f32; 3], stripes: bool) -> Div {
    let line = line * k;
    let slant = |b: Bounds<Pixels>, inset: Pixels| {
        let b = b.dilate(-inset);
        let dx = b.size.height * LEAN / 2.0;
        [b.origin + point(dx, px(0.0)), b.top_right() + point(dx, px(0.0)), b.bottom_right() - point(dx, px(0.0)), b.bottom_left() - point(dx, px(0.0))]
    };
    let drawn = canvas(|_, _, _| {}, move |b, _, window, _| {
        let [down, blur, dark] = shadow;
        let soft = |color: Hsla, blur: f32, down: f32| BoxShadow { offset: point(px(0.0), px(down * k)), ..orbiterm_ui::notice::light(color, blur * k) };
        around(window, b, &[soft(black().opacity(dark), blur, down), soft(light.0, light.1, 0.0)]);
        let (far, out, inn) = (slant(b, px(-k)), slant(b, px(0.0)), slant(b, px(line)));
        bars(window, rgb(18, 7, 2).opacity(0.95), [inn].into_iter());
        for (color, out, inn) in [(ring, far, out), (line_color, out, inn)] {
            bars(window, color, (0..4).map(|i| [out[i], out[(i + 1) % 4], inn[(i + 1) % 4], inn[i]]));
        }
        if !stripes {
            return;
        }
        let b = b.dilate(-px(line));
        let (h, wide) = (b.size.height, px(28.0 * k));
        let at = |x: Pixels, y: Pixels| point(x + (h / 2.0 - (y - b.top())) * LEAN, y);
        let ends = [b.left(), b.right() - wide];
        for left in ends {
            bars(window, hex(0x1c0d04), [[at(left, b.top()), at(left + wide, b.top()), at(left + wide, b.bottom()), at(left, b.bottom())]].into_iter());
        }
        let mask = ContentMask { bounds: Bounds::new(point(b.left() - h, b.top()), size(b.size.width + h * 2.0, h)) };
        window.with_content_mask(Some(mask), |window| {
            // Nine points of amber, nine of dark, leaning right, from the bottom right corner on.
            let (step, thick) = (px(25.46 * k), px(12.73 * k));
            let all = ends.into_iter().flat_map(|left| {
                (0..=((h + wide) / step) as usize + 1).map(move |i| {
                    let y = b.bottom() + wide - thick - step * i as f32;
                    [at(left, y), at(left + wide, y - wide), at(left + wide, y - wide + thick), at(left, y + thick)]
                })
            });
            bars(window, hex(AMBER), all);
        });
    });
    div().relative().flex().items_center().font_family(sans()).child(drawn.absolute().inset_0().size_full())
}

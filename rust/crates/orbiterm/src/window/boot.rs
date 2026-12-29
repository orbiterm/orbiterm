//! The start screen (`#boot`): the logo and the tagline until the first picture of the sessions is there, then 0.7 s of fading.

use crate::ui::scope::{cpx, fs};
use crate::ui::{self, c, ca, em, mono};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::t;
use orbiterm_ui::glow::glow;
use orbiterm_ui::pictures::{SHADOW_PAD, logo_large, logo_shadow};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

/// How long it takes to fade (`#boot` transition), and when motion is reduced.
pub(super) const FADE: Duration = Duration::from_millis(700);
const FADE_STILL: Duration = Duration::from_millis(200);

pub(super) fn fade(cx: &App) -> Duration {
    if cx.reduce_motion() { FADE_STILL } else { FADE }
}

/// `cubic-bezier(x1, y1, x2, y2)` at time `t` (0 to 1).
fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let at = |a: f32, b: f32, s: f32| 3.0 * a * s * (1.0 - s) * (1.0 - s) + 3.0 * b * s * s * (1.0 - s) + s * s * s;
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if at(x1, x2, mid) < t { lo = mid } else { hi = mid }
    }
    at(y1, y2, (lo + hi) / 2.0)
}

/// The logo's glow at rest (blur 16, alpha .65) and at the top of its pulse (30, .95), in the logo's orange.
static GLOWS: LazyLock<Option<(Arc<RenderImage>, Arc<RenderImage>)>> = LazyLock::new(|| Some((logo_shadow(16.0, 0.65, (255, 136, 0))?, logo_shadow(30.0, 0.95, (255, 136, 0))?)));

/// The screen, `since` it was first drawn; `going` is when its fade began.
pub(super) fn screen(since: Instant, going: Option<Instant>, window: &mut Window, cx: &App) -> Option<AnyElement> {
    let still = cx.reduce_motion();
    let shown = match going {
        Some(at) => {
            let k = at.elapsed().as_secs_f32() / fade(cx).as_secs_f32();
            if k >= 1.0 {
                return None;
            }
            // `transition: opacity` has the plain `ease` curve.
            1.0 - bezier(0.25, 0.1, 0.25, 1.0, k)
        }
        None => 1.0,
    };
    let e = since.elapsed().as_secs_f32();
    let (tag, rules) = if still { (1.0, 1.0) } else { (bezier(0.22, 1.0, 0.36, 1.0, (e - 0.12) / 0.42), bezier(0.22, 1.0, 0.36, 1.0, (e - 0.18) / 0.42)) };
    // `blogo`: 2.4 s, ease-in-out, scale and glow peak at the middle; it stands still once the fade began.
    let beat = if still || going.is_some() { 0.0 } else { bezier(0.42, 0.0, 0.58, 1.0, 1.0 - ((e % 2.4) / 1.2 - 1.0).abs()) };
    // Frames only while something moves and the window shows.
    if !window.is_covered() && (going.is_some() || !still) {
        window.request_animation_frame();
    }
    Some(root(shown, logo(beat), tag, rules).into_any_element())
}

fn logo(beat: f32) -> impl IntoElement {
    let (w, h) = (132.0, 132.0 * 320.0 / 404.0);
    let k = (1.0 + 0.04 * beat) * 132.0 / 404.0;
    let (rest, top) = GLOWS.as_ref().map(|(a, b)| (a.clone(), b.clone())).unzip();
    let full = 404.0 + 2.0 * SHADOW_PAD as f32;
    let tall = 320.0 + 2.0 * SHADOW_PAD as f32;
    let place = |d: Div| d.absolute().left(cpx(w / 2.0 - full * k / 2.0)).top(cpx(h / 2.0 - tall * k / 2.0)).w(cpx(full * k)).h(cpx(tall * k)).flex_none();
    div()
        .relative()
        .flex_none()
        .w(cpx(w))
        .h(cpx(h))
        .children(rest.map(|g| place(div()).opacity(1.0 - beat).child(img(g).size_full())))
        .children(top.map(|g| place(div()).opacity(beat).child(img(g).size_full())))
        .children(logo_large().map(|l| div().absolute().left(cpx(w / 2.0 - 404.0 * k / 2.0)).top(cpx(h / 2.0 - 320.0 * k / 2.0)).w(cpx(404.0 * k)).h(cpx(320.0 * k)).child(img(l).size_full())))
}

fn root(shown: f32, logo: impl IntoElement, tag: f32, rules: f32) -> impl IntoElement {
    // The rule beside the tagline grows from the side next to the words.
    let rule = |left: bool| {
        let (a, b) = (ca("accent", 0.0), ca("accent", 0.75));
        let line = div().h(cpx(1.0)).w(cpx(28.0 * rules)).bg(linear_gradient(90.0, linear_color_stop(if left { a } else { b }, 0.0), linear_color_stop(if left { b } else { a }, 1.0)));
        div().flex().flex_none().w(cpx(28.0)).h(cpx(1.0)).when(left, |d| d.justify_end()).opacity(rules).child(line)
    };
    let mut d = div()
        .absolute()
        .inset_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(cpx(14.0))
        .bg(c("bg"))
        .font_family(mono())
        .text_color(c("accent-soft"))
        .opacity(shown)
        .child(logo)
        .child(fs(div().text_size(em(1.6)).font_weight(FontWeight::BOLD).text_color(c("hi")).line_height(relative(1.1)).flex().child(glow("ORBITERM", 18.0, ca("accent", 0.6)).spaced(0.24))))
        .child(
            div()
                .relative()
                .top(cpx(6.0 * (1.0 - tag)))
                .opacity(tag)
                .flex()
                .items_center()
                .gap(cpx(12.0))
                .mt(cpx(-4.0))
                .text_size(cpx(13.0))
                .font_weight(FontWeight::MEDIUM)
                .child(rule(true))
                .child(ui::shape::spaced(&t("app.boot.tag"), 0.34 - 0.18 * tag, cpx(13.0)))
                .child(rule(false)),
        )
        .child(div().mt(cpx(20.0)).text_size(cpx(11.0)).text_color(c("dim")).child(ui::shape::spaced(&t("app.boot.stat"), 0.04, cpx(11.0))));
    // Fading, it no longer takes clicks (`pointer-events: none`).
    if shown >= 1.0 {
        d = d.occlude();
    }
    d
}

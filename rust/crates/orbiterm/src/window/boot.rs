//! The start screen (`#boot`): the logo and the tagline until the first picture of the sessions is there, then 0.7 s of fading.

use crate::ui::scope::{cpx, fs};
use crate::ui::{self, c, ca, em, mono};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::t;
use orbiterm_ui::ease::bezier;
use orbiterm_ui::glow::glow;
use orbiterm_ui::pictures::{logo_glow, logo_large};
use std::hash::{BuildHasher, RandomState};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

/// How long it takes to fade (`#boot` transition), and when motion is reduced.
pub(super) const FADE: Duration = Duration::from_millis(700);
const FADE_STILL: Duration = Duration::from_millis(200);

/// The taglines, and the one of this start: another by chance each time the app opens, the same until the screen is gone.
const TAGS: [&str; 3] = ["app.boot.tag", "app.boot.tag.terminal", "app.boot.tag.choice"];
static TAG: LazyLock<&str> = LazyLock::new(|| TAGS[(RandomState::new().hash_one(()) % TAGS.len() as u64) as usize]);

pub(super) fn fade(cx: &App) -> Duration {
    if cx.reduce_motion() { FADE_STILL } else { FADE }
}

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

/// The logo and its glow, at rest (16 px, .65) and at the top of its pulse (30 px, .95): one goes over into the other.
fn logo(beat: f32) -> impl IntoElement {
    let (w, h) = (132.0, 132.0 * 320.0 / 404.0);
    let k = 1.0 + 0.04 * beat;
    let place = |pad: f32| {
        let (wide, tall) = ((w + 2.0 * pad) * k, (h + 2.0 * pad) * k);
        div().absolute().left(cpx((w - wide) / 2.0)).top(cpx((h - tall) / 2.0)).w(cpx(wide)).h(cpx(tall)).flex_none()
    };
    let glow = |soft: f32, alpha: f32, shown: f32| logo_glow(w, soft, alpha).map(|(glow, pad)| place(pad).opacity(shown).child(img(glow).size_full()));
    div()
        .relative()
        .flex_none()
        .w(cpx(w))
        .h(cpx(h))
        .children(glow(16.0, 0.65, 1.0 - beat))
        .children(glow(30.0, 0.95, beat))
        .children(logo_large().map(|l| place(0.0).child(img(l).size_full())))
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
                .child(ui::shape::spaced(&t(*TAG), 0.34 - 0.18 * tag))
                .child(rule(false)),
        )
        .child(div().mt(cpx(20.0)).text_size(cpx(11.0)).text_color(c("dim")).child(ui::shape::spaced(&t("app.boot.stat"), 0.04)));
    // Fading, it no longer takes clicks (`pointer-events: none`).
    if shown >= 1.0 {
        d = d.occlude();
    }
    d
}

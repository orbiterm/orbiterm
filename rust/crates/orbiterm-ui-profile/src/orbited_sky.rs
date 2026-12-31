//! The pictures of Orbited's card: the season's sun with your orbit round it, and the colours they are drawn in.

use gpui::*;
use orbiterm_ui::{c, hand};

/// `k` of `a` in `b`, as CSS mixes them (`color-mix(in srgb, …)`).
pub(crate) fn mix(a: Hsla, k: f32, b: Hsla) -> Hsla {
    let (a, b) = (Rgba::from(a), Rgba::from(b));
    let m = |x: f32, y: f32| x * k + y * (1.0 - k);
    Rgba { r: m(a.r, b.r), g: m(a.g, b.g), b: m(a.b, b.b), a: 1.0 }.into()
}

fn hex(color: Hsla) -> String {
    let v = Rgba::from(color);
    let n = |x: f32| (x * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", n(v.r), n(v.g), n(v.b))
}

/// The accent hotter and deeper: the sun's core, its body, its dark limb.
pub(crate) struct Heat {
    pub hot: Hsla,
    pub warm: Hsla,
    pub deep: Hsla,
}

pub(crate) fn heat() -> Heat {
    let a = c("accent");
    Heat { hot: mix(a, 0.14, white()), warm: mix(a, 0.64, white()), deep: mix(a, 0.56, black()) }
}

/// A place on a tilted orbit after `share` of its way round: from its left end along the near side, then back along the far one.
pub(crate) fn on_orbit(share: f32, (x, y): (f32, f32), (rx, ry): (f32, f32), tilt: f32) -> (f32, f32) {
    const STEPS: usize = 96;
    let at = |i: usize| {
        let a = std::f32::consts::PI * (1.0 - 2.0 * i as f32 / STEPS as f32);
        (rx * a.cos(), ry * a.sin())
    };
    let step = |i: usize| (at(i + 1).0 - at(i).0).hypot(at(i + 1).1 - at(i).1);
    let mut left = share.rem_euclid(1.0) * (0..STEPS).map(step).sum::<f32>();
    let mut i = 0;
    while i + 1 < STEPS && left > step(i) {
        left -= step(i);
        i += 1;
    }
    let (a, b, k) = (at(i), at(i + 1), (left / step(i)).min(1.0));
    let (px, py) = (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k);
    let (sin, cos) = tilt.to_radians().sin_cos();
    (x + px * cos - py * sin, y + px * sin + py * cos)
}

/// The stars of its sky: where, how big and how bright.
const STARS: [(u32, u32, f32, f32); 14] = [
    (18, 14, 0.5, 0.2), (64, 9, 0.6, 0.28), (112, 20, 0.5, 0.18), (150, 10, 0.7, 0.4), (176, 30, 0.5, 0.28), (208, 12, 0.8, 0.55), (232, 34, 0.5, 0.35),
    (258, 8, 0.6, 0.5), (284, 22, 0.5, 0.3), (312, 10, 0.7, 0.45), (196, 52, 0.5, 0.3), (222, 104, 0.5, 0.25), (170, 100, 0.5, 0.2), (44, 104, 0.5, 0.14),
];

pub(crate) const SUN: (f32, f32) = (306.0, 84.0);
pub(crate) const ORBIT: (f32, f32) = (104.0, 27.0);

/// The sun, the bands on it and the ring round it, each in one flat colour; the ring is broken where it crosses the sun.
struct Flat {
    sun: String,
    band: String,
    ring: String,
    ground: String,
    head: String,
    star: String,
}

fn flat() -> Flat {
    let of = |name: &str| hex(c(name));
    Flat { sun: of("amber"), band: of("warn"), ring: of("sky"), ground: of("bg"), head: of("hi"), star: of("txt") }
}

/// The same sky in character cells `cell` units wide, for a theme that draws in its own hand: no light and no shading.
pub(crate) fn typed_sky(cell: f32) -> String {
    let Flat { sun, band, ring, ground, star, .. } = flat();
    let stars: String = STARS.iter().map(|(x, y, r, o)| format!(r#"<circle cx="{x}" cy="{y}" r="{r}" fill="{star}" opacity="{o}"/>"#)).collect();
    let dot = cell * 5.0 / 6.0;
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 328 114"><defs><pattern id="p" width="{cell}" height="{cell}" patternUnits="userSpaceOnUse"><rect width="{dot}" height="{dot}" fill="#fff"/></pattern><mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="328" height="114"><rect width="328" height="114" fill="url(#p)"/></mask><clipPath id="c"><circle cx="306" cy="84" r="64"/></clipPath></defs>
<g mask="url(#m)">{stars}<g transform="rotate(14 306 84)"><ellipse cx="306" cy="84" rx="104" ry="27" fill="none" stroke="{ring}" stroke-width="3"/></g><circle cx="306" cy="84" r="64" fill="{sun}"/>
<g clip-path="url(#c)" fill="{band}"><path d="M236 62q40-9 100-2v9q-60-7-100 2z"/><path d="M236 86q44-8 100-1v6q-56-7-100 1z"/><path d="M240 104q40-6 96 0v5q-56-6-96 0z"/></g>
<g transform="rotate(14 306 84)" fill="none"><path d="M202 84a104 27 0 1 0 208 0" stroke="{ring}" stroke-width="3"/><path d="M202 84a104 27 0 1 0 208 0" stroke="{ground}" stroke-width="5" clip-path="url(#c)"/></g></g></svg>"##
    )
}

/// The sun low in the corner and the orbit round it: 328 × 114 units, the card at its usual size.
pub(crate) fn sky() -> String {
    let Heat { hot, warm, deep } = heat();
    let (accent, txt, hot, warm, deep) = (hex(c("accent")), hex(c("txt")), hex(hot), hex(warm), hex(deep));
    let stars: String = STARS.iter().map(|(x, y, r, o)| format!(r#"<circle cx="{x}" cy="{y}" r="{r}" fill="{txt}" opacity="{o}"/>"#)).collect();
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 328 114"><defs>
<radialGradient id="g" gradientUnits="userSpaceOnUse" cx="0" cy="0" r="1" gradientTransform="translate(315 89) scale(176 128)"><stop offset="0" stop-color="{accent}" stop-opacity=".28"/><stop offset=".7" stop-color="{accent}" stop-opacity="0"/></radialGradient>
<radialGradient id="s" cx=".34" cy=".26" r=".86"><stop offset="0" stop-color="{hot}"/><stop offset=".26" stop-color="{warm}"/><stop offset=".6" stop-color="{accent}"/><stop offset="1" stop-color="{deep}"/></radialGradient>
<radialGradient id="b"><stop offset=".5" stop-color="{accent}" stop-opacity=".46"/><stop offset="1" stop-color="{accent}" stop-opacity="0"/></radialGradient>
<clipPath id="c"><circle cx="306" cy="84" r="64"/></clipPath></defs>
<rect width="328" height="114" fill="url(#g)"/>{stars}<circle cx="306" cy="84" r="112" fill="url(#b)"/>
<g transform="rotate(14 306 84)"><ellipse cx="306" cy="84" rx="104" ry="27" fill="none" stroke="{warm}" stroke-opacity=".58"/></g>
<circle cx="306" cy="84" r="64" fill="url(#s)"/>
<g clip-path="url(#c)" fill="{deep}" fill-opacity=".26"><path d="M236 62q40-9 100-2v9q-60-7-100 2z"/><path d="M236 86q44-8 100-1v6q-56-7-100 1z"/><path d="M240 104q40-6 96 0v5q-56-6-96 0z"/></g>
<path d="M246.5 60.5A64 64 0 0 1 300 20.3" fill="none" stroke="{hot}" stroke-opacity=".6" stroke-width=".8"/>
<g transform="rotate(14 306 84)" fill="none"><path d="M202 84a104 27 0 1 0 208 0" stroke="{hot}" stroke-opacity=".82" stroke-width="1.1"/><path d="M202 84a104 27 0 1 0 208 0" stroke="{deep}" stroke-opacity=".78" stroke-width="1.3" clip-path="url(#c)"/></g></svg>"##
    )
}

/// The same planet small, for the card of one line.
pub(crate) fn planet() -> String {
    if hand::own() {
        let Flat { sun, ring, head, .. } = flat();
        return format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><g fill="none" stroke="{ring}" stroke-width="1.5"><ellipse cx="16" cy="16" rx="14.5" ry="5" transform="rotate(-20 16 16)"/></g><circle cx="16" cy="16" r="8.2" fill="{sun}"/>
<g transform="rotate(-20 16 16)"><path d="M1.5 16a14.5 5 0 1 0 29 0" fill="none" stroke="{ring}" stroke-width="1.5"/><circle cx="6.4" cy="19.6" r="1.9" fill="{head}"/></g></svg>"##
        );
    }
    let Heat { hot, warm, deep } = heat();
    let (accent, hot, warm, deep) = (hex(c("accent")), hex(hot), hex(warm), hex(deep));
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><defs><radialGradient id="s" cx=".34" cy=".26" r=".86"><stop offset="0" stop-color="{hot}"/><stop offset=".26" stop-color="{warm}"/><stop offset=".6" stop-color="{accent}"/><stop offset="1" stop-color="{deep}"/></radialGradient></defs>
<g transform="rotate(-20 16 16)"><ellipse cx="16" cy="16" rx="14.5" ry="5" fill="none" stroke="{warm}" stroke-opacity=".58"/></g><circle cx="16" cy="16" r="8.2" fill="url(#s)"/>
<g transform="rotate(-20 16 16)"><path d="M1.5 16a14.5 5 0 1 0 29 0" fill="none" stroke="{hot}" stroke-opacity=".82" stroke-width="1.1"/><circle cx="6.4" cy="19.6" r="1.9" fill="{hot}"/></g></svg>"##
    )
}

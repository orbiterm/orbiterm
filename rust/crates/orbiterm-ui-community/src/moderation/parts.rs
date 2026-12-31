//! What the console is drawn with: its fixed colours (the admin plate's: terminal black, cream, orange, like the plate and
//! DANGER, not themed but in the two themes with a look of their own), its icons, the plate and the choice of a few.

use crate::common::read_font;
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::ease;
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::motion::{ms, toward};
use orbiterm_ui::{c, ca, down, em, shape};
use orbiterm_ui::notice::light;
use orbiterm_ui::scope::cpx;
use std::rc::Rc;
use std::time::Duration;

pub fn bg() -> Hsla {
    if hand::own() { transparent_black() } else { rgb(0x0f0907).into() }
}
pub fn cream(a: f32) -> Hsla {
    if hand::own() { ca("txt", a) } else { Hsla::from(rgb(0xfff1de)).opacity(a) }
}
pub fn orange() -> Hsla {
    if hand::own() { c("amber") } else { rgb(0xff8a1a).into() }
}
pub fn ink() -> Hsla {
    if hand::own() { c("bg") } else { rgb(0x1a0d00).into() }
}
pub fn txt2() -> Hsla {
    if hand::own() { c("txt2") } else { rgb(0xd9c3a8).into() }
}
pub fn txt3() -> Hsla {
    if hand::own() { c("txt3") } else { rgb(0xb39a82).into() }
}
pub fn amber() -> Hsla {
    if hand::own() { c("amber") } else { rgb(0xffd23f).into() }
}
pub fn red_text() -> Hsla {
    if hand::own() { orbiterm_ui::mix(c("hi"), c("red"), 0.78) } else { rgb(0xff8a8a).into() }
}
pub fn redc(a: f32) -> Hsla {
    if hand::own() { ca("red", a) } else { Hsla::from(rgb(0xff4d4d)).opacity(a) }
}
pub fn line() -> Hsla {
    if hand::own() { orbiterm_ui::line() } else { cream(0.16) }
}
pub fn hair() -> Hsla {
    if hand::own() { orbiterm_ui::hair() } else { cream(0.09) }
}
pub fn raise() -> Hsla {
    if hand::own() { transparent_black() } else { cream(0.045) }
}

/// The page's rem is 16 px and the app's text 12.5 pt: CSS rem to the kit's em.
pub fn rem(n: f32) -> Rems {
    em(n * 1.28)
}

/// The same in pixels.
pub fn rem_px(n: f32) -> Pixels {
    cpx(n * 16.0)
}

/// CSS pixels of text to the kit's em.
pub fn fs(px_: f32) -> Rems {
    em(px_ / 12.5)
}

/// css's `inset 0 0 0 1px`: a hairline inside the edge that takes no room.
pub fn ring(color: Hsla) -> BoxShadow {
    BoxShadow { spread_radius: cpx(1.0), inset: true, ..light(color, 0.0) }
}

/// css's `inset 0 1px 0`: light along the top edge.
pub fn lip(color: Hsla) -> BoxShadow {
    BoxShadow { offset: point(px(0.0), cpx(1.0)), inset: true, ..light(color, 0.0) }
}

/// A filling in a box whose corners are `radius` css px round: the lowest `high` css px of it (all of it when None), from the
/// left for `share` of its width, cut along the corners as css's `overflow: hidden` cuts it.
pub fn filling(radius: f32, high: Option<f32>, share: f32, color: impl Into<Background>) -> impl IntoElement {
    let color = color.into();
    let draw = move |b: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
        let r = cpx(radius).min(b.size.height / 2.0);
        let top = high.map_or(b.top(), |h| b.bottom() - cpx(h));
        // How far the round corner leaves the side at this height.
        let cut = |y: Pixels| {
            let into = f32::from(r - (y - b.top()).min(b.bottom() - y)).max(0.0);
            r - px((f32::from(r).powi(2) - into.powi(2)).max(0.0).sqrt())
        };
        const STEPS: usize = 24;
        let heights = || (0..=STEPS).map(|i| top + (b.bottom() - top) * (i as f32 / STEPS as f32));
        let end = b.left() + b.size.width * share;
        let mut path = PathBuilder::fill();
        path.move_to(point(b.left() + cut(top), top));
        for y in heights() {
            path.line_to(point(b.left() + cut(y), y));
        }
        for y in heights().collect::<Vec<_>>().into_iter().rev() {
            path.line_to(point(end.min(b.right() - cut(y)).max(b.left() + cut(y)), y));
        }
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    };
    canvas(|_, _, _| {}, draw).absolute().inset_0().size_full()
}

/// Comes in once, from `above` css px over its place.
pub fn drop_in(id: impl Into<ElementId>, above: f32, el: Div) -> AnimationElement<Div> {
    let easing = |k| ease::bezier(0.22, 1.0, 0.36, 1.0, k);
    el.with_animation(id, Animation::new(Duration::from_millis(260)).with_easing(easing), move |el, k| el.opacity(k).relative().top(-cpx(above) * (1.0 - k)))
}

macro_rules! ic {
    ($name:ident, $body:literal) => {
        pub const $name: &str = concat!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 16\" fill=\"none\" stroke=\"#000\" stroke-width=\"1.5\" stroke-linecap=\"round\" stroke-linejoin=\"round\">",
            $body,
            "</svg>"
        );
    };
}
ic!(SHIELD, r#"<path d="M8 1.5 13.5 3.5v4c0 3.2-2.3 5.6-5.5 7-3.2-1.4-5.5-3.8-5.5-7v-4z"/>"#);
ic!(SLOW, r#"<circle cx="8" cy="8.5" r="5.5"/><path d="M8 5.5v3l2 1.25M6.25 1.5h3.5"/>"#);
ic!(BAN, r#"<circle cx="8" cy="8" r="6"/><path d="M3.9 3.9l8.2 8.2"/>"#);
ic!(EYE, r#"<path d="M1.75 8s2.25-4.25 6.25-4.25S14.25 8 14.25 8 12 12.25 8 12.25 1.75 8 1.75 8z"/><circle cx="8" cy="8" r="1.75"/><path d="M2.5 13.5l11-11"/>"#);
ic!(BELL, r#"<path d="M4 7a4 4 0 0 1 8 0c0 3 1.25 4 1.25 4H2.75S4 10 4 7z"/><path d="M6.75 13.25a1.4 1.4 0 0 0 2.5 0"/>"#);
ic!(WARN, r#"<path d="M8 2.25 14.25 13H1.75z"/><path d="M8 6.5v3M8 11.4v.1"/>"#);

/// A kind of curb: the colours of its icon box and rule (the CSS's `--k` and `--kt`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Shield,
    Slow,
    Ban,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Ban, Kind::Slow, Kind::Shield];

    pub fn id(self) -> &'static str {
        match self {
            Kind::Shield => "shield",
            Kind::Slow => "slow",
            Kind::Ban => "ban",
        }
    }

    pub fn parse(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.id() == s)
    }

    pub fn icon(self) -> &'static str {
        match self {
            Kind::Shield => SHIELD,
            Kind::Slow => SLOW,
            Kind::Ban => BAN,
        }
    }

    /// The tint of its box (`--k`) at an opacity.
    pub fn tint(self, a: f32) -> Hsla {
        match self {
            Kind::Shield => cream(a),
            Kind::Slow => amber().opacity(a),
            Kind::Ban => redc(a),
        }
    }

    /// The colour of its icon and its lit edges (`--kt`).
    pub fn lit(self, a: f32) -> Hsla {
        match self {
            Kind::Shield => cream(a),
            Kind::Slow => amber().opacity(a),
            Kind::Ban => red_text().opacity(a),
        }
    }
}

/// How long a curb lasts, as the form offers it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Dur {
    H1,
    H24,
    D7,
}

impl Dur {
    pub const ALL: [Dur; 3] = [Dur::H1, Dur::H24, Dur::D7];

    pub fn id(self) -> &'static str {
        match self {
            Dur::H1 => "1h",
            Dur::H24 => "24h",
            Dur::D7 => "7d",
        }
    }

    pub fn minutes(self) -> i64 {
        match self {
            Dur::H1 => 60,
            Dur::H24 => 1440,
            Dur::D7 => 10080,
        }
    }

    /// What a form opens on.
    pub fn default_for(kind: Kind) -> Dur {
        if kind == Kind::Shield { Dur::H24 } else { Dur::H1 }
    }
}

/// A choice of a few in the console's colours: the picked one on an orange thumb, red when it is the heavy one. ← → go on to
/// the next one while it has the focus, which a click gives it.
pub fn choice<T: Clone + PartialEq + 'static>(
    id: &'static str,
    label: SharedString,
    now: &T,
    all: Vec<(T, SharedString)>,
    heavy: bool,
    focus: &FocusHandle,
    pick: impl Fn(&T, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let (pick, own) = (Rc::new(pick), hand::own());
    let at = all.iter().position(|(v, _)| v == now).unwrap_or(0);
    let (next, before) = (all[(at + 1) % all.len()].0.clone(), all[(at + all.len() - 1) % all.len()].0.clone());
    let (step, focused) = (pick.clone(), focus.clone());
    let n = all.len() as f32;
    let (hi, lo, edge, over) = if heavy {
        (redc(0.46), redc(0.26), redc(0.6), Hsla::from(rgb(0xffc8c8)).opacity(0.28))
    } else {
        (orange().opacity(0.5), orange().opacity(0.3), orange().opacity(0.55), Hsla::from(rgb(0xffe2be)).opacity(0.32))
    };
    let thumb = toward("thumb", at as f32, Duration::from_millis(300), move |at| {
        div().absolute().top_0().bottom_0().left(relative(at / n)).w(relative(1.0 / n)).rounded_full().bg(down(hi, lo)).shadow(vec![ring(edge), lip(over)]).into_any_element()
    });
    div()
        .id(id)
        .track_focus(focus)
        .on_mouse_down(MouseButton::Left, move |_, window, cx| window.focus(&focused, cx))
        .on_key_down(move |ev, window, cx| {
            let to = match ev.keystroke.key.as_str() {
                "right" => &next,
                "left" => &before,
                _ => return,
            };
            cx.stop_propagation();
            step(to, window, cx);
        })
        .flex()
        .flex_none()
        .when(!own, |d| d.p(rem(0.1875)).rounded_full().bg(cream(0.06)).shadow(vec![ring(line())]))
        .role(Role::RadioGroup)
        .aria_label(label)
        .child(div().relative().flex().when(!own, |d| d.child(thumb.curve(ease::spring).calm())).children(all.iter().enumerate().map(|(i, (value, text))| {
            let on = value == now;
            let (v, pick) = (value.clone(), pick.clone());
            // Every button is as wide as the widest label (a grid of equal columns in main).
            let sizer = div().h_0().overflow_hidden().flex().flex_col().children(all.iter().map(|(_, t)| div().invisible().child(t.clone())));
            div()
                .id((id, i))
                .relative()
                .min_w(rem(4.5))
                .h(rem(1.875))
                .px(rem(0.875))
                .rounded_full()
                .cursor(shape::pointer())
                .whitespace_nowrap()
                .font_family(read_font())
                .text_size(fs(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .aria_label(text.clone())
                .transition(ms(150))
                .when(own && i > 0, |d| d.border_l_1().border_color(hair()))
                .map(|d| match on {
                    true if own => d.text_color(if heavy { red_text() } else { hand::on() }).as_chosen_word(),
                    true => d.text_color(cream(1.0)),
                    false => d.text_color(txt2()).hover(move |s| if own { s.bg(hand::touch(0.0)).text_color(hand::on()) } else { s.text_color(cream(1.0)) }),
                })
                .child(sizer)
                .child(div().absolute().inset_0().flex().items_center().justify_center().child(text.clone()))
                .on_click(move |_, window, cx| pick(&v, window, cx))
        })))
}

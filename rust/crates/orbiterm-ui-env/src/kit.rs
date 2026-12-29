//! What the env screens are made of (Swift EnvKit): capsule buttons, faces, a project's tile and its orbit of people, chips,
//! cards, bands. Sizes are EnvKit's rem (`r`) or points (`u`), both of the app's text size.

use crate::icons;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_env::api::Msg;
use orbiterm_env::editor::Tone;
use orbiterm_env::hub::PillKind;
use orbiterm_env::kit::{self as ek, Role};
use orbiterm_env::types::EnvPerson;
use orbiterm_ui::{c, ca, em, hair, icon, mono, shape, tip};
use std::rc::Rc;
use std::time::Duration;

/// `x` rem of the Swift kit: 16 points each, at the app's smallest text.
pub fn r(x: f32) -> Rems {
    em(x * 16.0 / orbiterm_ui::TEXT)
}

/// A size in points, at the app's smallest text.
pub fn u(points: f32) -> Rems {
    em(points / orbiterm_ui::TEXT)
}

/// An icon `x` rem tall.
pub fn ic(svg: &'static str, x: f32, color: Hsla) -> Svg {
    icon(svg, x * 16.0 / orbiterm_ui::TEXT, color)
}

/// `x` rem less `n` css pixels: a border of ours that main's SwiftUI shape doesn't have in its layout.
pub fn less_px(x: f32, n: f32) -> Rems {
    em((x * 16.0 - n / orbiterm_ui::scope::zoom()) / orbiterm_ui::TEXT)
}

pub fn sans() -> SharedString {
    shape::family_of("system")
}

/// A stronger hairline, for what can be pressed.
pub fn hair2() -> Hsla {
    ca("accent", 0.28)
}

/// The two ANSI colours of a face, by what its id hashes to.
const PAIRS: [(usize, usize); 12] = [(12, 3), (13, 5), (11, 3), (10, 2), (7, 6), (13, 9), (15, 7), (7, 12), (11, 6), (13, 14), (14, 12), (10, 3)];
/// A project tile's looks; variant 0 is the molten accent.
const TILES: [(usize, usize); 4] = [(11, 3), (7, 6), (13, 5), (10, 2)];

fn ansi(i: usize) -> Hsla {
    c(&format!("a{i}"))
}

fn blend(a: Hsla, b: Hsla) -> Background {
    linear_gradient(155.0, linear_color_stop(a, 0.0), linear_color_stop(b, 1.0))
}

fn down(a: Hsla, b: Hsla) -> Background {
    linear_gradient(180.0, linear_color_stop(a, 0.0), linear_color_stop(b, 1.0))
}

/// The chosen row or tile: warm glass.
pub fn chosen() -> Background {
    down(ca("accent", 0.24), ca("accent", 0.11))
}

pub fn ring() -> Hsla {
    ca("accent", 0.46)
}

// ---------- buttons ----------

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// The one thing to do here: molten accent.
    Primary,
    Second,
    /// Red words; `Confirm` is the red answer of a question.
    Danger,
    Confirm,
    Ghost,
    GhostDanger,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Size {
    Xs,
    Sm,
    Md,
    Lg,
}

/// How far what a button started is.
#[derive(Clone, Copy, PartialEq)]
pub enum Step {
    Idle,
    /// A spinner and the words given; not to be pressed.
    Busy,
    Done,
    /// "Try again", and it can be.
    Failed,
}

type Click = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A capsule with an icon before its words, or an icon alone. The shared kit's buttons have neither the shape nor the four sizes.
#[derive(IntoElement)]
pub struct Btn {
    id: ElementId,
    label: SharedString,
    kind: Kind,
    size: Size,
    icon: Option<&'static str>,
    lead: Option<AnyElement>,
    round: bool,
    key: Option<SharedString>,
    help: Option<SharedString>,
    off: bool,
    step: Step,
    click: Option<Click>,
}

pub fn btn(id: impl Into<ElementId>, label: impl Into<SharedString>, kind: Kind, size: Size) -> Btn {
    Btn { id: id.into(), label: label.into(), kind, size, icon: None, lead: None, round: false, key: None, help: None, off: false, step: Step::Idle, click: None }
}

/// Only an icon, in a circle; `label` is its note and its name for VoiceOver.
pub fn round(id: impl Into<ElementId>, svg: &'static str, label: impl Into<SharedString>, size: Size) -> Btn {
    let label = label.into();
    Btn { icon: Some(svg), round: true, help: Some(label.clone()), ..btn(id, label, Kind::Second, size) }
}

impl Btn {
    pub fn icon(mut self, svg: &'static str) -> Self {
        self.icon = Some(svg);
        self
    }
    /// Something of the caller's own before the words: a project's tile.
    pub fn lead(mut self, art: impl IntoElement) -> Self {
        self.lead = Some(art.into_any_element());
        self
    }
    /// The key that does the same, drawn on the button.
    pub fn key(mut self, key: &str) -> Self {
        self.key = Some(key.to_owned().into());
        self
    }
    pub fn help(mut self, text: String) -> Self {
        self.help = Some(text.into());
        self
    }
    pub fn off(mut self, off: bool) -> Self {
        self.off = off;
        self
    }
    /// While it works, and after: `words` stand there instead of its own.
    pub fn step(mut self, step: Step, words: impl Into<SharedString>) -> Self {
        self.step = step;
        if step != Step::Idle {
            self.label = words.into();
        }
        self
    }
    pub fn click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.click = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Btn {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let (h, pad, text, art) = match self.size {
            Size::Xs => (1.5, 0.625, 0.75, 0.75),
            Size::Sm => (1.75, 0.75, 0.75, 0.8125),
            Size::Md => (2.0, 0.9375, 0.8125, 0.875),
            Size::Lg => (2.25, 1.1875, 0.875, 0.9375),
        };
        let off = self.off || self.step == Step::Busy || self.step == Step::Done;
        let ink = match self.kind {
            Kind::Primary | Kind::Confirm => c("ink"),
            Kind::Second => c("txt"),
            Kind::Danger | Kind::GhostDanger => c("red-soft"),
            Kind::Ghost => c("accent-soft"),
        };
        let ghost = matches!(self.kind, Kind::Ghost | Kind::GhostDanger);
        let svg = match self.step {
            Step::Idle => self.icon,
            Step::Busy => None,
            Step::Done => Some(icons::CHECK),
            Step::Failed => Some(icons::AGAIN),
        };
        let kind = self.kind;
        div()
            .id(self.id.clone())
            .role(accesskit::Role::Button)
            .aria_label(self.label.clone())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(r(0.4375))
            .h(r(h))
            .map(|d| if self.round { d.w(r(h)) } else { d.px(less_px(if ghost { 0.5 } else { pad }, 1.0)) })
            .rounded_full()
            .border_1()
            .font_family(sans())
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(r(text))
            .text_color(ink)
            .whitespace_nowrap()
            .map(|d| match kind {
                Kind::Primary => d.border_color(transparent_black()).bg(down(c("accent-soft"), c("accent"))),
                Kind::Second => d.border_color(hair2()).bg(ca("glass-top", 0.6)),
                Kind::Danger => d.border_color(ca("red", 0.38)).bg(ca("red", 0.1)),
                Kind::Confirm => d.border_color(transparent_black()).bg(c("red")),
                Kind::Ghost | Kind::GhostDanger => d.border_color(transparent_black()),
            })
            // A press never takes the keyboard from where it is.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .when(self.step == Step::Busy, |d| d.child(spinner(ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "spin".into()), 0.875, ink, cx)))
            .children(self.lead)
            .children(svg.map(|s| ic(s, art, ink)))
            .when(!self.round, |d| d.child(self.label.clone()))
            .children(self.key.filter(|_| self.step == Step::Idle).map(|k| {
                div().ml(r(0.125)).px(r(0.3125)).rounded(r(0.25)).bg(if kind == Kind::Primary { ca("ink", 0.18) } else { ca("txt", 0.1) }).text_size(r(0.6875)).child(k)
            }))
            .when_some(self.help, |d, h| d.tooltip(tip(h)))
            .map(|d| match self.click.filter(|_| !off) {
                Some(f) => d
                    .cursor(shape::pointer())
                    .tab_index(0)
                    .focus_visible(|s| s.border_color(c("hi")))
                    .hover(move |s| match kind {
                        Kind::Primary => s.bg(down(c("accent-pale"), c("accent-soft"))),
                        Kind::Second => s.bg(ca("glass-top", 0.9)).border_color(ca("accent", 0.5)),
                        Kind::Danger => s.bg(ca("red", 0.2)),
                        Kind::Confirm => s.bg(c("red-soft")),
                        Kind::Ghost | Kind::GhostDanger => s.bg(ca("accent", 0.12)),
                    })
                    .on_click(move |ev, window, cx| {
                        cx.stop_propagation();
                        f(ev, window, cx);
                    }),
                // Something that works now isn't faded: it says so.
                None => d.cursor_default().when(self.off || self.step == Step::Busy, |d| d.opacity(if self.off { 0.42 } else { 0.7 })),
            })
    }
}

/// Three quarters of a ring that turns while something works.
pub fn spinner(id: impl Into<ElementId>, size: f32, color: Hsla, cx: &App) -> AnyElement {
    let arc = ic(icons::ARC, size, color);
    if cx.reduce_motion() {
        return arc.into_any_element();
    }
    arc.with_animation(id, Animation::new(Duration::from_millis(800)).repeat(), |s, d| s.with_transformation(Transformation::rotate(percentage(d)))).into_any_element()
}

/// How far a share is, 0 to 1.
pub fn bar(id: impl Into<ElementId>, value: f64, label: String) -> impl IntoElement {
    let value = value.clamp(0.0, 1.0);
    div()
        .id(id)
        .role(accesskit::Role::ProgressIndicator)
        .aria_label(label)
        .aria_numeric_value(value * 100.0)
        .aria_min_numeric_value(0.0)
        .aria_max_numeric_value(100.0)
        .h(r(0.375))
        .w_full()
        .rounded_full()
        .overflow_hidden()
        .border_1()
        .border_color(hair())
        .bg(ca("deep", 0.6))
        .child(div().h_full().w(relative(value as f32)).rounded_full().bg(linear_gradient(90.0, linear_color_stop(c("accent-soft"), 0.0), linear_color_stop(c("accent"), 1.0))))
}

// ---------- people ----------

fn letters(p: &EnvPerson, size: f32, color: Hsla) -> Div {
    if ek::is_bot(&p.id) {
        return div().child(ic(icons::ROBOT, size * 0.55, color));
    }
    div().text_size(r(size * 0.38)).line_height(relative(1.0)).font_family(sans()).font_weight(FontWeight::BOLD).text_color(color).child(shape::upper(&ek::initials(&p.name, if size <= 1.5 { 1 } else { 2 })))
}

/// A person's face: their picture when it is there, else initials on two of the theme's colours (Orbit Bot is a robot).
pub fn face(p: &EnvPerson, size: f32, cx: &mut App) -> Div {
    let (a, b) = if ek::is_bot(&p.id) { (14, 6) } else { PAIRS[(ek::hash(&p.id) % 12) as usize] };
    let picture = p.avatar.as_deref().and_then(|url| orbiterm_ui::pictures::picture(url, (size * 48.0) as u32, cx));
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(r(size))
        .rounded_full()
        .overflow_hidden()
        .bg(blend(ansi(a), ansi(b)))
        .map(|d| match picture {
            Some(pic) => d.child(img(pic).absolute().inset_0().size_full().rounded_full().object_fit(ObjectFit::Cover)),
            None => d.child(letters(p, size, c("ink"))),
        })
}

/// Somebody who has not answered yet: hollow, with a dashed ring.
pub fn face_waiting(p: &EnvPerson, size: f32, cx: &mut App) -> Div {
    let (a, _) = if ek::is_bot(&p.id) { (14, 6) } else { PAIRS[(ek::hash(&p.id) % 12) as usize] };
    let picture = p.avatar.as_deref().and_then(|url| orbiterm_ui::pictures::picture(url, (size * 48.0) as u32, cx));
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(r(size))
        .p(px(2.0))
        .rounded_full()
        .border(px(1.5))
        .border_dashed()
        .border_color(ansi(a).opacity(0.9))
        .map(|d| match picture {
            Some(pic) => d.child(img(pic).size_full().rounded_full().object_fit(ObjectFit::Cover).opacity(0.7)),
            None => d.child(letters(p, size, c("txt2"))),
        })
}

/// Faces side by side, overlapping, each cut out of `ground`, with "+n" for the rest.
pub fn faces(people: &[EnvPerson], size: f32, max: usize, ground: Hsla, cx: &mut App) -> Div {
    let rest = people.len().saturating_sub(max);
    let last = people.len().min(max) + usize::from(rest > 0);
    let cut = |i: usize| div().flex_none().when(i > 0, |d| d.ml(r(-0.375))).when(i + 1 < last, |d| d.mr(px(-4.0))).p(px(2.0)).rounded_full().bg(ground);
    div()
        .flex()
        .flex_none()
        .items_center()
        .children(people.iter().take(max).enumerate().map(|(i, p)| cut(i).child(face(p, size, cx))))
        .when(rest > 0, |d| {
            let more = div().flex().items_center().justify_center().size(r(size)).rounded_full().bg(ca("glass-top", 0.9)).text_size(r(0.625)).font_weight(FontWeight::BOLD).text_color(c("txt"));
            d.child(cut(max).child(more.child(tp("env.kit.faces.plus", &[("count", &rest.to_string())]))))
        })
}

pub fn role_chip(role: Role) -> Div {
    let (fg, fill, edge, svg) = match role {
        Role::Owner => (c("accent-pale"), ca("accent", 0.16), ca("accent", 0.42), icons::CROWN),
        Role::Admin => (c("amber"), ca("amber", 0.1), ca("amber", 0.32), icons::SHIELD),
        Role::Member => (c("txt2"), transparent_black(), hair2(), icons::PERSON),
        Role::Invited => (c("txt2"), transparent_black(), c("faint"), icons::CLOCK),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(r(0.3125))
        .h(r(1.375))
        .px(r(0.5625))
        .rounded_full()
        .border_1()
        .when(role == Role::Invited, |d| d.border_dashed())
        .border_color(edge)
        .bg(fill)
        .text_size(r(0.6875))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .whitespace_nowrap()
        .child(ic(svg, 0.6875, fg))
        .child(t(role.key()))
}

/// A count or a state in a small capsule: `Ok` in the accent, `Warn` in amber, `Off` without a colour.
pub fn tag(text: String, svg: Option<&'static str>, kind: PillKind) -> Div {
    let (fg, fill, edge) = match kind {
        PillKind::Ok => (c("accent-pale"), ca("accent", 0.16), ca("accent", 0.42)),
        PillKind::Warn => (c("amber"), ca("amber", 0.1), ca("amber", 0.32)),
        _ => (c("txt2"), transparent_black(), hair2()),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(r(0.3125))
        .h(r(1.375))
        .px(r(0.5625))
        .rounded_full()
        .border_1()
        .border_color(edge)
        .bg(fill)
        .text_size(r(0.6875))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .whitespace_nowrap()
        .children(svg.map(|s| ic(s, 0.6875, fg)))
        .child(text)
}

// ---------- a project ----------

#[derive(Clone, Copy, PartialEq)]
pub enum Tile {
    Normal,
    /// Shared, but not linked to a folder here.
    Off,
    /// An invite.
    Waiting,
}

/// What SwiftUI's `.saturation(0.35)` and `.colorMultiply(white 0.8)` make of a colour.
fn muted(color: Hsla) -> Hsla {
    let o = color.to_rgb();
    let luma = 0.213 * o.r + 0.715 * o.g + 0.072 * o.b;
    let mix = |v: f32| (luma + (v - luma) * 0.35) * 0.8;
    Hsla::from(Rgba { r: mix(o.r), g: mix(o.g), b: mix(o.b), a: o.a })
}

/// A project's tile: a squircle with its letter.
pub fn tile(letter: &str, variant: usize, size: f32, mode: Tile) -> Div {
    let (a, b) = match variant {
        0 => (c("accent-pale"), c("accent")),
        v => (ansi(TILES[(v - 1) % 4].0), ansi(TILES[(v - 1) % 4].1)),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(r(size))
        .rounded(r(size * 0.3))
        .font_family(sans())
        .text_size(r(size * 0.46))
        .line_height(relative(1.0))
        .font_weight(FontWeight::EXTRA_BOLD)
        .map(|d| match mode {
            Tile::Waiting => d.border(px(1.5)).border_dashed().border_color(ca("accent-soft", 0.7)).text_color(c("accent-soft")),
            Tile::Off => d.bg(blend(muted(a), muted(b))).text_color(c("ink")),
            Tile::Normal => d.bg(blend(a, b)).text_color(c("ink")).shadow(vec![glow(0.26, 20.0, 6.0)]),
        })
        .child(shape::upper(letter))
}

/// Who shares, an arc, and the project that waits: an invite in one picture.
pub fn handoff(from: &EnvPerson, letter: &str, variant: usize, size: f32, cx: &mut App) -> Div {
    let art = |svg: &'static str| gpui::svg().data(svg.as_bytes()).absolute().inset_0().w(r(4.5)).h(r(2.5)).text_color(c("accent-soft"));
    div()
        .flex()
        .flex_none()
        .items_center()
        .child(face(from, size, cx))
        .child(div().relative().flex_none().w(r(4.5)).h(r(2.5)).mx(r(-0.25)).child(art(icons::HAND_ARC)).child(art(icons::HAND_HEAD)))
        .child(tile(letter, variant, size, Tile::Waiting))
}

/// "5 minutes ago". `at`: seconds since 1970.
pub fn ago(at: f64) -> String {
    ek::ago_text((chrono::Utc::now().timestamp() - at as i64).max(0))
}

/// `blur` as css's: twice the radius the Swift app writes.
fn glow(alpha: f32, blur: f32, y: f32) -> BoxShadow {
    BoxShadow { color: ca("accent", alpha), offset: point(px(0.0), px(y)), blur_radius: px(blur), spread_radius: px(0.0), inset: false }
}

/// A share as the app draws its sessions: the project is a planet and its people ride the ring (who has not answered yet is
/// dashed). Nothing in it moves. `lit` and `stamp` are for the moment something was shared.
#[derive(Default)]
pub struct Orbit<'a> {
    pub letter: &'a str,
    pub variant: usize,
    pub seats: &'a [(EnvPerson, bool)],
    pub width: f32,
    pub lit: bool,
    pub stamp: bool,
    /// Nothing is shared yet: a document instead of a letter.
    pub empty: bool,
    /// A share that syncs has an ember on its ring.
    pub ember: bool,
}

impl Orbit<'_> {
    pub fn draw(self, cx: &mut App) -> Div {
        let w = self.width;
        let h = w * 112.0 / 176.0;
        let art = |svg: &'static str, color: Hsla| gpui::svg().data(svg.as_bytes()).absolute().inset_0().w(r(w)).h(r(h)).text_color(color);
        let ring = ca("accent-soft", if self.lit { 0.7 } else { 0.34 });
        let planet = w * if self.empty { 0.22 } else { 0.25 };
        let seat = w * if self.seats.len() > 6 { 0.15 } else { 0.17 };
        let n = self.seats.len().max(1) as f32;
        let body = if self.empty {
            tile("", self.variant, planet, Tile::Normal).opacity(0.9).child(ic(icons::DOC, planet * 0.46, c("ink")))
        } else {
            tile(self.letter, self.variant, planet, Tile::Normal)
        };
        let body = if self.lit { body.shadow(vec![glow(0.75, 36.0, 0.0)]) } else { body };
        div()
            .relative()
            .flex_none()
            .w(r(w))
            .h(r(h))
            .child(art(icons::ORBIT_OUTER, ca("accent", 0.22)))
            .child(art(icons::ORBIT_RING, ring))
            .child(div().absolute().left(r((w - planet) / 2.0)).top(r((h - planet) / 2.0)).child(body))
            .child(art(icons::ORBIT_NEAR, ring))
            .when(self.ember, |d| {
                let dot = w * 5.2 / 176.0;
                d.child(div().absolute().left(r(w * 10.0 / 176.0 - dot / 2.0)).top(r((h - dot) / 2.0)).size(r(dot)).rounded_full().bg(c("accent-pale")).shadow(vec![glow(0.9, 12.0, 0.0)]))
            })
            .children(self.seats.iter().enumerate().map(|(i, (p, waiting))| {
                let a = (-90.0 + 360.0 / n * i as f32).to_radians();
                let (x, y) = (w * (0.5 + 0.443 * a.cos()), h * (0.5 + 0.375 * a.sin()));
                let f = if *waiting { face_waiting(p, seat, cx).bg(c("bg")) } else { face(p, seat, cx) };
                div().absolute().left(r(x - seat / 2.0)).top(r(y - seat / 2.0)).child(f)
            }))
            .when(self.stamp, |d| {
                let s = 1.375;
                d.child(
                    div()
                        .absolute()
                        .left(r(w * 0.64 - s))
                        .top(r(h * 0.26))
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(r(s))
                        .rounded_full()
                        .bg(c("accent-pale"))
                        .shadow(vec![glow(0.9, 16.0, 0.0)])
                        .child(ic(icons::CHECK, s * 0.6, c("ink"))),
                )
            })
    }
}

// ---------- words ----------

/// A share's state in words and an icon, never by its colour alone. `help` is the whole error, when it has one.
pub fn status(id: impl Into<ElementId>, kind: PillKind, text: String, help: Option<String>, cx: &App) -> Stateful<Div> {
    let id = id.into();
    let (color, svg) = match kind {
        PillKind::Ok => (c("accent-soft"), icons::CHECK),
        PillKind::Warn => (c("amber"), icons::WARN),
        PillKind::Off => (c("txt3"), icons::UNLINKED),
        PillKind::Bad => (c("red-soft"), icons::OFFLINE),
        PillKind::Syncing => (c("accent-soft"), icons::SYNC),
    };
    let lead = if kind == PillKind::Syncing { spinner(ElementId::NamedChild(std::sync::Arc::new(id.clone()), "spin".into()), 0.6875, color, cx) } else { ic(svg, 0.75, color).into_any_element() };
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(r(0.3125))
        .text_size(r(0.6875))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color)
        .whitespace_nowrap()
        .child(lead)
        .child(text)
        .when_some(help, |d, h| d.tooltip(tip(h)))
}

/// A file or a name in a box, with an icon before it.
pub fn chip(text: String, svg: Option<&'static str>, dashed: bool) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(r(0.3125))
        .h(r(1.625))
        .px(r(0.5))
        .rounded(r(0.4375))
        .border_1()
        .when(dashed, |d| d.border_dashed())
        .border_color(c("faint"))
        .bg(ca("deep", 0.3))
        .font_family(mono())
        .text_size(r(0.75))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c("txt2"))
        .children(svg.map(|s| ic(s, 0.75, c("txt3"))))
        .child(crate::track::tight(text, -0.01))
}

/// A file's path: its folder dim, its name strong.
pub fn path(p: &str, size: f32) -> Div {
    let cut = p.rfind('/').map_or(0, |i| i + 1);
    div()
        .flex()
        .min_w_0()
        .font_family(mono())
        .text_size(r(size))
        .child(crate::track::tight(p[..cut].to_owned(), -0.01).text_color(c("txt3")).font_weight(FontWeight::MEDIUM))
        .child(crate::track::tight(p[cut..].to_owned(), -0.01).flex_none().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD))
}

/// A variable's name inside a sentence.
pub fn var(name: &str) -> Div {
    div()
        .flex_none()
        .px(r(0.375))
        .rounded(r(0.3125))
        .bg(ca("accent", 0.12))
        .font_family(mono())
        .text_size(r(0.75))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c("accent-pale"))
        .child(crate::track::tight(name.to_owned(), -0.01))
}

/// What stands out in a line of the catalog.
pub struct Span {
    text: String,
    color: Hsla,
    weight: FontWeight,
    mono: bool,
    ground: Option<Hsla>,
}

pub fn strong(text: &str, color: Hsla) -> Span {
    Span { text: text.to_owned(), color, weight: FontWeight::SEMIBOLD, mono: false, ground: None }
}

/// The same in the code font: a file's path.
pub fn code(text: &str, color: Hsla) -> Span {
    Span { mono: true, ..strong(text, color) }
}

/// A variable's name with thin spaces that don't break, so that its ground stays in one piece; `danger`: one that makes programs run
/// code.
pub fn name_tag(name: &str, danger: bool) -> Span {
    let (color, ground) = if danger { (c("red-soft"), ca("red", 0.14)) } else { (c("accent-pale"), ca("accent", 0.12)) };
    Span { ground: Some(ground), ..code(&format!("\u{202f}{name}\u{202f}"), color) }
}

/// Given to the catalog in place of a word that `rich` sets by itself.
pub const MARK: [&str; 4] = ["\u{1}", "\u{2}", "\u{3}", "\u{4}"];

/// Text that wraps as one, with parts of it set apart.
#[derive(IntoElement)]
pub struct Rich(Vec<(String, Option<Span>)>);

/// `raw` with the n-th of `spans` where the n-th `MARK` stands (the last one given for a mark that comes again).
pub fn rich(raw: &str, spans: Vec<Span>) -> Rich {
    let mut spans: Vec<Option<Span>> = spans.into_iter().map(Some).collect();
    let mut out: Vec<(String, Option<Span>)> = vec![(String::new(), None)];
    for ch in raw.chars() {
        match (ch as usize).checked_sub(1).and_then(|i| spans.get_mut(i)).and_then(Option::take) {
            Some(span) => out.extend([(span.text.clone(), Some(span)), (String::new(), None)]),
            None if ch < '\u{5}' => {}
            None => out.last_mut().expect("never empty").0.push(ch),
        }
    }
    out.retain(|p| !p.0.is_empty());
    Rich(out)
}

/// `words` with the first `part` in them strong: "**2** files".
pub fn stress(words: &str, part: &str) -> Rich {
    match words.find(part).filter(|_| !part.is_empty()) {
        Some(at) => rich(&format!("{}{}{}", &words[..at], MARK[0], &words[at + part.len()..]), vec![strong(part, c("hi"))]),
        None => rich(words, Vec::new()),
    }
}

impl RenderOnce for Rich {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let base = window.text_style();
        let mut runs = Vec::new();
        let mut text = String::new();
        for (part, span) in self.0 {
            let mut run = base.to_run(part.len());
            if let Some(s) = span {
                run.color = s.color;
                run.font.weight = s.weight;
                run.background_color = s.ground;
                if s.mono {
                    run.font.family = mono();
                }
            }
            runs.push(run);
            text.push_str(&part);
        }
        StyledText::new(text).with_runs(runs)
    }
}

/// The faint dot between two facts.
pub fn dot() -> Div {
    div().flex_none().size(px(3.0)).rounded_full().bg(c("faint"))
}

/// A quiet line under a part.
pub fn note(svg: &'static str, text: String) -> Div {
    div()
        .flex()
        .gap(r(0.5))
        .text_size(r(0.75))
        .text_color(c("txt3"))
        .child(div().pt(r(0.1)).child(ic(svg, 0.8, c("txt3"))))
        .child(div().flex_1().min_w_0().child(text))
}

/// Something that went wrong, said where it did.
pub fn trouble(text: String) -> Div {
    div().flex().gap(r(0.375)).text_size(r(0.75)).text_color(c("red-soft")).child(div().pt(r(0.1)).child(ic(icons::WARN, 0.8, c("red-soft")))).child(div().flex_1().min_w_0().child(text))
}

/// The capital letters above a part, with a count. `hot`: somebody waits for an answer. `rule`: a line to the end.
pub fn section(text: String, count: Option<String>, hot: bool, rule: bool) -> Div {
    div()
        .flex()
        .items_center()
        .gap(r(0.5))
        .text_size(r(0.6875))
        .when(hot, |d| d.child(div().flex_none().size(r(0.375)).rounded_full().bg(c("accent")).shadow(vec![glow(0.9, 8.0, 0.0)])))
        .child(div().flex_none().font_weight(FontWeight::BOLD).text_color(if hot { c("accent-soft") } else { c("txt3") }).child(shape::spaced(&shape::upper(&text), 0.1, r(0.6875))))
        .children(count.map(|n| div().flex_none().text_color(c("dim")).child(n)))
        .child(div().flex_1().when(rule, |d| d.h(px(1.0)).bg(hair())))
}

/// The corners of a `card`'s first and last row that are filled: a box doesn't cut its rows to its own round corners.
pub fn ends<E: Styled>(row: E, first: bool, last: bool) -> E {
    let row = if first { row.rounded_t(r(0.8125)) } else { row };
    if last { row.rounded_b(r(0.8125)) } else { row }
}

/// A list in one box, a hairline between its rows.
pub fn card(rows: Vec<AnyElement>) -> Div {
    div()
        .flex()
        .flex_col()
        .rounded(r(0.875))
        .overflow_hidden()
        .border_1()
        .border_color(hair())
        .bg(ca("txt", 0.045))
        .children(rows.into_iter().enumerate().map(|(i, row)| div().when(i > 0, |d| d.border_t_1().border_color(hair())).child(row)))
}

// ---------- choosing ----------

/// A tick box; the row around it is what is pressed.
pub fn tick(on: bool, round: bool) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(r(1.125))
        .map(|d| if round { d.rounded_full() } else { d.rounded(r(0.3125)) })
        .border(px(1.5))
        .border_color(if on { c("accent") } else { c("dim") })
        .bg(if on { c("accent") } else { ca("deep", 0.5) })
        .when(on, |d| d.child(ic(icons::CHECK, 0.75, c("ink"))))
}

pub fn radio(on: bool) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(r(1.125))
        .rounded_full()
        .border(px(1.5))
        .border_color(if on { c("accent") } else { c("dim") })
        .when(on, |d| d.bg(c("accent")).child(div().size(r(0.5)).rounded_full().bg(c("ink"))))
}

pub fn toggled(on: bool) -> accesskit::Toggled {
    if on { accesskit::Toggled::True } else { accesskit::Toggled::False }
}

/// A search field: a magnifier, the words, and the key that brings one there while it is empty.
pub fn search(input: gpui_base::input::Input, hint: Option<String>) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(r(0.5))
        .h(r(2.0))
        .px(r(0.75))
        .rounded(r(0.625))
        .border_1()
        .border_color(hair2())
        .bg(ca("deep", 0.45))
        .font_family(sans())
        .text_size(r(0.8125))
        .text_color(c("hi"))
        .child(ic(icons::LOOK, 0.8125, c("txt3")))
        .child(div().flex_1().min_w_0().child(input))
        .children(hint.map(|h| div().flex_none().text_size(r(0.6875)).font_weight(FontWeight::SEMIBOLD).text_color(c("dim")).child(h)))
}

/// A friend to pick: face, name, tag, a round tick.
pub fn friend(id: impl Into<ElementId>, p: &EnvPerson, on: bool, cx: &mut App, pick: impl Fn(&mut Window, &mut App) + 'static) -> impl IntoElement {
    let tag = ek::tag(p.tag);
    let label = tag.as_ref().map_or_else(|| p.name.clone(), |tag| format!("{} {tag}", p.name));
    let face = face(p, 2.0, cx);
    div()
        .id(id)
        .role(accesskit::Role::CheckBox)
        .aria_label(label)
        .aria_toggled(toggled(on))
        .flex()
        .min_w_0()
        .items_center()
        .gap(r(0.625))
        .pl(r(0.625))
        .pr(r(0.75))
        .h(r(3.25))
        .rounded(r(0.75))
        .border_1()
        .border_color(if on { ring() } else { hair() })
        .map(|d| if on { d.bg(chosen()) } else { d.bg(ca("txt", 0.045)).hover(|s| s.bg(ca("txt", 0.08)).border_color(hair2())) })
        .cursor(shape::pointer())
        .tab_index(0)
        .focus_visible(|s| s.border_color(c("hi")))
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(move |_, window, cx| pick(window, cx))
        .child(face)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(orbiterm_ui::one_line(p.name.clone()).text_size(r(0.8125)).font_weight(FontWeight::SEMIBOLD).text_color(c("hi")))
                .children(tag.map(|tag| div().font_family(mono()).text_size(r(0.6875)).text_color(c("txt3")).child(tag))),
        )
        .child(tick(on, true))
}

/// One of what `segments` offers: its value, its word, and how many there are.
pub type Seg<T> = (T, String, Option<usize>);

/// A choice of a few in one capsule, the chosen one lit. The shared kit's has no counts and other corners.
pub fn segments<T: Clone + PartialEq + 'static>(id: &'static str, label: String, now: &T, all: Vec<Seg<T>>, small: bool, off: bool, pick: impl Fn(&T, &mut Window, &mut App) + 'static) -> impl IntoElement {
    let pick = Rc::new(pick);
    div()
        .id(id)
        .role(accesskit::Role::TabList)
        .when(!label.is_empty(), |d| d.aria_label(label))
        .flex()
        .flex_none()
        .p(r(0.1875))
        .rounded_full()
        .border_1()
        .border_color(hair())
        .bg(ca("deep", 0.45))
        .font_family(sans())
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(r(if small { 0.75 } else { 0.8125 }))
        .when(off, |d| d.opacity(0.42))
        .children(all.into_iter().enumerate().map(|(i, (value, word, n))| {
            let (on, pick) = (value == *now, pick.clone());
            div()
                .id((id, i))
                .role(accesskit::Role::Tab)
                .aria_label(word.clone())
                .aria_selected(on)
                .flex()
                .items_center()
                .justify_center()
                .gap(r(0.375))
                .h(r(if small { 1.5 } else { 1.875 }))
                .px(r(if small { 0.75 } else { 1.0 }))
                .rounded_full()
                .border_1()
                .border_color(if on { ca("accent", 0.62) } else { transparent_black() })
                .whitespace_nowrap()
                .text_color(if on { c("hi") } else { c("txt2") })
                .when(on, |d| d.bg(down(ca("accent", 0.48), ca("accent", 0.28))))
                .when(!on && !off, |d| d.hover(|s| s.text_color(c("hi")).bg(ca("txt", 0.05))))
                .child(word)
                .children(n.map(|n| div().text_size(r(0.6875)).text_color(if on { c("accent-pale") } else { c("txt3") }).child(n.to_string())))
                .when(!off, |d| {
                    d.cursor(shape::pointer())
                        .tab_index(0)
                        .focus_visible(|s| s.border_color(c("hi")))
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                        .on_click(move |_, window, cx| pick(&value, window, cx))
                })
        }))
}

// ---------- questions ----------

/// "Are you sure" under what it is about: an icon, a question, what happens, Cancel and the answer.
pub struct Confirm {
    pub id: usize,
    pub icon: &'static str,
    pub title: String,
    pub text: String,
    pub button: String,
    /// Its warm look, for bringing something back; else red.
    pub warm: bool,
    pub busy: Option<String>,
    pub error: Option<String>,
}

impl Confirm {
    pub fn draw(self, cancel: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static, go: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Div {
        let tint = if self.warm { "accent" } else { "red" };
        let busy = self.busy.is_some();
        div()
            .flex()
            .items_center()
            .gap(r(0.75))
            .px(r(1.0))
            .py(r(0.875))
            .map(|d| if self.warm { d.rounded(r(0.75)).border_1().border_color(ca(tint, 0.3)).bg(ca(tint, 0.08)) } else { d.border_t_1().border_color(ca(tint, 0.3)).bg(down(ca(tint, 0.1), ca(tint, 0.05))) })
            .child(bubble(self.icon, tint, if self.warm { c("accent-soft") } else { c("red-soft") }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(r(0.8125)).font_weight(FontWeight::SEMIBOLD).text_color(c("hi")).child(self.title))
                    .child(div().text_size(r(0.75)).text_color(c("txt2")).child(self.text))
                    .children(self.error.map(|e| trouble(e).pt(r(0.25)))),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(r(0.5))
                    .child(btn(("ask-no", self.id), t("env.kit.cancel"), Kind::Second, Size::Sm).off(busy).click(cancel))
                    .child({
                        let words = self.busy.unwrap_or_default();
                        btn(("ask-yes", self.id), self.button, if self.warm { Kind::Primary } else { Kind::Confirm }, Size::Sm).step(if busy { Step::Busy } else { Step::Idle }, words).click(go)
                    }),
            )
    }
}

/// An icon on a round wash of its colour.
pub fn bubble(svg: &'static str, tint: &str, color: Hsla) -> Div {
    div().flex().flex_none().items_center().justify_center().size(r(1.75)).rounded_full().bg(ca(tint, 0.16)).child(ic(svg, 0.875, color))
}

/// "1 file", "4 variables": what the catalog says for a number.
pub fn count(key: &str, n: usize) -> String {
    Msg::with(key, &[("count", n.to_string())]).render()
}

/// Names after each other as the language joins them: "Ada, Linus and Grace".
pub fn names(all: &[String]) -> String {
    match all {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => {
            let and = if orbiterm_base::i18n::lang() == "tr" { " ve " } else if first.len() > 1 { ", and " } else { " and " };
            format!("{}{and}{last}", first.join(", "))
        }
    }
}

// ---------- bands ----------

/// Something a screen says above its content: an icon, the words, and what can be done about it. warn: a choice to make;
/// info: quiet.
pub fn band(tone: Tone, svg: &'static str, words: Vec<AnyElement>, actions: Vec<AnyElement>) -> Div {
    let info = tone == Tone::Info;
    let tint = if tone == Tone::Danger { "red" } else { "amber" };
    let color = match tone {
        Tone::Info => c("txt3"),
        Tone::Warn => c("amber"),
        Tone::Danger => c("red-soft"),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(r(0.75))
        .pl(r(0.5))
        .pr(r(0.375))
        .py(r(0.375))
        .min_h(r(if info { 2.25 } else { 2.75 }))
        .rounded(r(0.75))
        .border_1()
        .border_color(if info { hair() } else { ca(tint, if tone == Tone::Danger { 0.34 } else { 0.3 }) })
        .bg(if info { ca("deep", 0.35) } else { ca(tint, 0.08) })
        .font_family(sans())
        .child(if info { div().flex().flex_none().items_center().justify_center().size(r(1.5)).child(ic(svg, 0.8125, color)) } else { bubble(svg, tint, color) })
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(r(0.4375))
                .text_size(r(if info { 0.75 } else { 0.8125 }))
                .text_color(if info { c("txt2") } else { c("txt") })
                .children(words),
        )
        .when(!actions.is_empty(), |d| d.child(div().flex().flex_none().items_center().gap(r(0.375)).children(actions)))
}

/// A band's words: two lines at most.
pub fn say(text: String) -> AnyElement {
    div().min_w_0().line_clamp(2).child(text).into_any_element()
}

/// Two answers of the same weight in one capsule: "Theirs | Mine".
pub fn pair(id: usize, first: (String, impl Fn(&mut Window, &mut App) + 'static), second: (String, impl Fn(&mut Window, &mut App) + 'static)) -> Div {
    let half = |which: &'static str, label: String| {
        div()
            .id((which, id))
            .role(accesskit::Role::Button)
            .aria_label(label.clone())
            .flex()
            .items_center()
            .h(r(1.625))
            .px(r(0.75))
            .rounded_full()
            .text_size(r(0.75))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c("txt"))
            .cursor(shape::pointer())
            .tab_index(0)
            .focus_visible(|s| s.bg(ca("accent", 0.3)))
            .hover(|s| s.bg(ca("accent", 0.18)))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .child(label)
    };
    div()
        .flex()
        .flex_none()
        .p(r(0.125))
        .rounded_full()
        .border_1()
        .border_color(hair2())
        .bg(ca("deep", 0.45))
        .child(half("pair-a", first.0).on_click(move |_, window, cx| first.1(window, cx)))
        .child(half("pair-b", second.0).on_click(move |_, window, cx| second.1(window, cx)))
}

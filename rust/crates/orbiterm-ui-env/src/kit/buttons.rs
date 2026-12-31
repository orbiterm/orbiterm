//! Buttons, round buttons, the spinner and the progress bar.
use super::*;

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

/// A capsule with an icon before its words, or an icon alone. The shared kit's buttons have neither the shape nor the four sizes.
#[derive(IntoElement)]
pub struct Btn {
    pub(super) id: ElementId,
    pub(super) label: SharedString,
    pub(super) kind: Kind,
    pub(super) size: Size,
    pub(super) icon: Option<&'static str>,
    pub(super) wide: Option<f32>,
    pub(super) lead: Option<AnyElement>,
    pub(super) round: bool,
    pub(super) key: Option<SharedString>,
    pub(super) help: Option<SharedString>,
    pub(super) off: bool,
    pub(super) pad: Option<f32>,
    pub(super) step: Step,
    pub(super) click: Option<Click>,
}

pub fn btn(id: impl Into<ElementId>, label: impl Into<SharedString>, kind: Kind, size: Size) -> Btn {
    Btn { id: id.into(), label: label.into(), kind, size, icon: None, wide: None, lead: None, round: false, key: None, help: None, off: false, pad: None, step: Step::Idle, click: None }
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
    /// The icon's own width, in rem, when it isn't as wide as high.
    pub fn wide(mut self, w: Option<f32>) -> Self {
        self.wide = w;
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
    /// Other room at its sides than its size has, in rem.
    pub fn pad(mut self, pad: f32) -> Self {
        self.pad = Some(pad);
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
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if hand::own() {
            return self.in_letters(window, cx).into_any_element();
        }
        let of = |part: &'static str| ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), part.into());
        let hand = Hand {
            over: window.use_keyed_state(of("over"), cx, |_, _| false),
            down: window.use_keyed_state(of("down"), cx, |_, _| false),
            wide: window.use_keyed_state(of("wide"), cx, |_, _| px(0.0)),
        };
        let free = !self.off && matches!(self.step, Step::Idle | Step::Failed) && self.click.is_some();
        let full = |on: bool| f32::from(u8::from(on));
        let (lit, held) = (full(free && *hand.over.read(cx)), full(free && *hand.down.read(cx)));
        let (light, press, words) = (of("light"), of("press"), of("words"));
        let now = self.step;
        moving(light, lit, Move::Out(0.12), move |lit, _| {
            moving(press, held, os(Move::Out(0.1), Move::Glide(0.1)), move |held, _| {
                // The Mac's words change over 0.15 s when what it started goes on.
                anew(words, os(now, Step::Idle), Move::Out(0.15), move |come, cx| self.draw(hand, lit, held, come, cx)).into_any_element()
            })
            .into_any_element()
        })
        .into_any_element()
    }
}

impl Size {
    /// How high a button is, the room at its sides, its text and its icon, in rem.
    fn rem(self) -> (f32, f32, f32, f32) {
        match self {
            Size::Xs => (1.5, 0.625, 0.75, 0.75),
            Size::Sm => (1.75, 0.75, 0.75, 0.8125),
            Size::Md => (2.0, 0.9375, 0.8125, 0.875),
            Size::Lg => (2.25, 1.1875, 0.875, 0.9375),
        }
    }
}

/// What a button knows of the pointer, and how wide it stands.
struct Hand {
    over: Entity<bool>,
    down: Entity<bool>,
    wide: Entity<Pixels>,
}

fn set(state: &Entity<bool>, on: bool, cx: &mut App) {
    if *state.read(cx) != on {
        state.update(cx, |s, cx| {
            *s = on;
            cx.notify();
        });
    }
}

impl Btn {
    /// The button of the two themes with a hand of their own: `[ ]` round its words, or a thin box; one with only an icon has no
    /// frame. Nothing about it moves.
    fn in_letters(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let over = window.use_keyed_state(ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "over".into()), cx, |_, _| false);
        let (h, pad, text, art) = self.size.rem();
        let faint = self.off || self.step == Step::Busy;
        let click = self.click.filter(|_| !faint && self.step != Step::Done);
        let lit = click.is_some() && *over.read(cx);
        let main = self.kind == Kind::Primary && !faint;
        let ink = match self.kind {
            _ if faint => c("dim2"),
            Kind::Primary => if lit { hand::main_ink_over() } else { hand::main_ink() },
            _ if lit => hand::on(),
            Kind::Second | Kind::Ghost => c("txt2"),
            Kind::Danger | Kind::Confirm | Kind::GhostDanger => c("red"),
        };
        let svg = match self.step {
            Step::Idle => self.icon,
            Step::Busy => None,
            Step::Done => Some(icons::CHECK),
            Step::Failed => Some(icons::AGAIN),
        };
        div()
            .id(self.id)
            .role(accesskit::Role::Button)
            .aria_label(self.label.clone())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(r(0.4375))
            .h(r(h))
            .font_family(sans())
            .font_weight(FontWeight::BOLD)
            .text_size(r(text))
            .text_color(ink)
            .whitespace_nowrap()
            .map(|d| match (self.round, main) {
                (true, _) => d.w(r(h)),
                (_, true) => d.px(r(pad)).as_main_key().when(lit, |d| d.as_main_key_over()),
                (_, false) => d.px(r(if matches!(self.kind, Kind::Ghost | Kind::GhostDanger) { 0.625 } else { self.pad.unwrap_or(pad) })).as_key().when(lit, |d| d.as_key_over()),
            })
            .on_hover(move |on, _, cx| set(&over, *on, cx))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .when(self.step == Step::Busy, |d| d.child(spinner(0.875, ink)))
            .children(self.lead)
            .children(svg.map(|s| ic(s, art, ink)))
            .when(!self.round, |d| d.child(orbiterm_ui::one_line(self.label).max_w(r(18.0))))
            .children(self.key.filter(|_| self.step == Step::Idle).map(|key| {
                div().text_size(r(0.6875)).font_weight(FontWeight::NORMAL).text_color(if main && hand::blocks() { ink } else { c("txt3") }).child(key)
            }))
            .when_some(self.help, |d, h| d.tooltip(tip(h)))
            .map(|d| match click {
                Some(f) => d.cursor(shape::pointer()).tab_index(0).focus_visible(|s| s.border_1().border_color(hand::on())).on_click(move |ev, window, cx| {
                    cx.stop_propagation();
                    f(ev, window, cx);
                }),
                None => d.cursor_default(),
            })
    }

    /// `lit`: how far the pointer has lit it, `held`: how far it is pressed in, `come`: how far its words have come, 0 to 1 each.
    fn draw(self, hand: Hand, lit: f32, held: f32, come: f32, cx: &mut App) -> AnyElement {
        let (h, pad, text, art) = self.size.rem();
        let kind = self.kind;
        let ghost = matches!(kind, Kind::Ghost | Kind::GhostDanger);
        let pad = if ghost { 0.5 } else { self.pad.unwrap_or(pad) };
        // Pressed it is 0.97 as large, and keeps its place.
        let k = 1.0 - 0.03 * held;
        let room = *hand.wide.read(cx);
        let off = self.off || self.step == Step::Busy || self.step == Step::Done;
        // What can't be pressed is faint and paler; "done" isn't, it says so.
        let faint = self.off || self.step == Step::Busy;
        let tone = |color: Hsla| if faint { paler(color, 0.6) } else { color };
        let ink = match kind {
            Kind::Primary | Kind::Confirm => c("ink"),
            Kind::Second => c("txt"),
            Kind::Danger | Kind::GhostDanger => c("red-soft"),
            Kind::Ghost => c("accent-soft"),
        };
        let ink = if matches!(kind, Kind::Primary | Kind::Confirm) { tone(ink) } else { mix(tone(ink), c("hi"), lit) };
        let svg = match self.step {
            Step::Idle => self.icon,
            Step::Busy => None,
            Step::Done => Some(icons::CHECK),
            Step::Failed => Some(icons::AGAIN),
        };
        // Edges in the light and a solid one's own shadow; nothing is cast by one that can't be pressed.
        let cast = |color: &str, alpha: f32| if faint { transparent_black() } else { ca(color, alpha) };
        let light = match kind {
            Kind::Primary => [edges(white().opacity(0.38), 0.12), vec![shade(cast("accent", 0.32), 0.375, 1.25)]].concat(),
            Kind::Confirm => [edges(white().opacity(0.3), 0.0), vec![shade(cast("red", 0.3), 0.375, 1.25)]].concat(),
            Kind::Second => edges(ca("hi", 0.11), 0.0),
            Kind::Danger | Kind::Ghost | Kind::GhostDanger => Vec::new(),
        };
        let wide = hand.wide.clone();
        let inside = div()
            .flex()
            .items_center()
            .gap(r(0.4375 * k))
            .when(come < 1.0, |d| d.opacity(come))
            .when(self.step == Step::Busy, |d| d.child(spinner(0.875, ink)))
            .children(self.lead)
            .children(svg.map(|s| ic(s, art * k, ink).when_some(self.wide, |d, w| d.w(r(w * k)))))
            // A name in it can be long (a nickname, a folder): it ends in "…" and leaves room for what stands beside the button.
            .when(!self.round, |d| d.child(orbiterm_ui::one_line(self.label.clone()).max_w(r(18.0))))
            .children(self.key.filter(|_| self.step == Step::Idle).map(|key| {
                div().ml(r(0.125)).px(r(0.3125)).rounded(r(0.25)).bg(if kind == Kind::Primary { ca("ink", 0.18) } else { ca("txt", 0.1) }).text_size(r(0.6875 * k)).child(key)
            }));
        let button = div()
            .id(self.id.clone())
            .role(accesskit::Role::Button)
            .aria_label(self.label.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(r(h * k))
            .map(|d| if self.round { d.w(r(h * k)) } else { d.px(less_px(pad * k, 1.0)) })
            .when(held > 0.0, |d| d.w(room * k))
            .rounded_full()
            .border_1()
            .font_family(sans())
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(r(text * k))
            .text_color(ink)
            .whitespace_nowrap()
            .map(|d| match kind {
                Kind::Primary => d.border_color(transparent_black()).bg(down(tone(mix(c("accent-soft"), c("accent-pale"), lit)), tone(mix(c("accent"), c("accent-soft"), lit)))),
                Kind::Second => d.border_color(hair2()).bg(ca("glass-top", 0.6 + 0.3 * lit)),
                Kind::Danger => d.border_color(ca("red", 0.38)).bg(ca("red", 0.1 + 0.1 * lit)),
                Kind::Confirm => d.border_color(transparent_black()).bg(tone(c("red"))),
                Kind::Ghost | Kind::GhostDanger => d.border_color(transparent_black()).bg(ca("accent", 0.12 * lit)),
            })
            .shadow(light)
            .on_hover(move |on, _, cx| set(&hand.over, *on, cx))
            // A press never takes the keyboard from where it is.
            .on_mouse_down(MouseButton::Left, {
                let down = hand.down.clone();
                move |_, window, cx| {
                    window.prevent_default();
                    set(&down, true, cx);
                }
            })
            .on_mouse_up(MouseButton::Left, {
                let down = hand.down.clone();
                move |_, _, cx| set(&down, false, cx)
            })
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| set(&hand.down, false, cx))
            .when(held == 0.0, |d| d.child(canvas(move |b, _, cx| wide.update(cx, |w, _| *w = b.size.width), |_, (), _, _| ()).absolute().inset(px(-1.0))))
            .child(inside)
            .when_some(self.help, |d, h| d.tooltip(tip(h)))
            .map(|d| match self.click.filter(|_| !off) {
                Some(f) => d.cursor(shape::pointer()).tab_index(0).focus_visible(focused).on_click(move |ev, window, cx| {
                    cx.stop_propagation();
                    f(ev, window, cx);
                }),
                None => d.cursor_default().when(faint, |d| d.opacity(0.42)),
            });
        if held > 0.0 { div().flex().flex_none().items_center().justify_center().w(room).h(r(h)).child(button).into_any_element() } else { button.into_any_element() }
    }
}

/// Three quarters of a ring that turns while something works, with reduced motion too. The window turns it by itself. Or `|`, `/`,
/// `-` and `\` in turn.
#[derive(IntoElement)]
pub struct Spinner {
    size: f32,
    color: Hsla,
}

pub fn spinner(size: f32, color: Hsla) -> Spinner {
    Spinner { size, color }
}

impl RenderOnce for Spinner {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        if hand::own() {
            return hand::turning("spinner", self.color, cx).into_any_element();
        }
        ic(icons::ARC, self.size, self.color).with_timed_transformation(turn(800).always()).into_any_element()
    }
}

/// Once round in `ms`.
pub(super) fn turn(ms: u64) -> TimedTransformation {
    TimedTransformation::rotation(Duration::from_millis(ms), Transformation::default()).with_max_fps(60.0)
}

/// How far a share is, 0 to 1.
pub fn bar(id: impl Into<ElementId>, value: f64, label: String) -> impl IntoElement {
    let value = value.clamp(0.0, 1.0);
    let bar = div().id(id).role(accesskit::Role::ProgressIndicator).aria_label(label).aria_numeric_value(value * 100.0).aria_min_numeric_value(0.0).aria_max_numeric_value(100.0);
    if hand::own() {
        return bar.h(r(0.5)).w_full().child(moving("bar-fill", value as f32, Move::Glide(0.3), |value, _| {
            div().size_full().children(hand::bar(value, c("accent"), hand::Rail(10.0, 7.0))).into_any_element()
        }));
    }
    bar.relative()
        .h(r(0.375))
        .w_full()
        .rounded_full()
        .border_1()
        .border_color(hair())
        .bg(ca("deep", 0.6))
        // The Mac's glows, Windows cuts it off at the bar.
        .when(cfg!(windows), |d| d.overflow_hidden())
        .child(moving("bar-fill", value as f32, Move::Glide(0.3), |value, _| {
            div()
                .absolute()
                .top(px(-1.0))
                .bottom(px(-1.0))
                .left(px(-1.0))
                .w(relative(value))
                .rounded_full()
                .bg(blend(c("accent-pale"), c("accent")))
                .when(value > 0.0, |d| d.shadow(vec![shade(ca("accent", 0.6), 0.0, 0.75)]).child(molten(4.0, &accent_stops()).rounded_full()))
                .when(cfg!(windows), |d| d.child(glint()))
                .into_any_element()
        }))
}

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
    pub(super) lead: Option<AnyElement>,
    pub(super) round: bool,
    pub(super) key: Option<SharedString>,
    pub(super) help: Option<SharedString>,
    pub(super) off: bool,
    pub(super) step: Step,
    pub(super) click: Option<Click>,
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

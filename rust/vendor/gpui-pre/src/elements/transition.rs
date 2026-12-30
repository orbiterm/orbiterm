//! ORBITERM: css's `transition` for what an element's states change (hover, pressed, focused, another base style): its ground,
//! border, text colour, strength and shadows go from where they are now to where the new state has them. The numbers are the
//! browsers': colours are mixed premultiplied in sRGB, a gradient changes at once, a way that turns back takes only as long as it
//! had gone.

use crate::{App, Background, BackgroundTag, BoxShadow, Fill, GlobalElementId, Hsla, Rgba, Style, Window, point, px};
use scheduler::Instant;
use std::time::Duration;

/// What of an element a [`StyleTransition`] can take over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Fading {
    Background = 1,
    Border = 2,
    Text = 4,
    Opacity = 8,
    Shadow = 16,
}

/// How long an element's state changes take, and by which curve.
#[derive(Clone, Copy, Debug)]
pub struct StyleTransition {
    lasts: Duration,
    waits: Duration,
    curve: fn(f32) -> f32,
    parts: u8,
    calm: bool,
    gradients: bool,
    coming: bool,
}

impl StyleTransition {
    /// Everything it can fade, for as long as this. `curve` takes 0..1 to how far it has come.
    pub fn new(lasts: Duration, curve: fn(f32) -> f32) -> Self {
        Self { lasts, waits: Duration::ZERO, curve, parts: u8::MAX, calm: false, gradients: false, coming: false }
    }

    /// Another curve.
    pub fn curve(mut self, curve: fn(f32) -> f32) -> Self {
        self.curve = curve;
        self
    }

    /// Only these: the others change at once, as what css's `transition` doesn't name.
    pub fn only(mut self, parts: &[Fading]) -> Self {
        self.parts = parts.iter().fold(0, |all, part| all | *part as u8);
        self
    }

    /// css's `transition-delay`.
    pub fn after(mut self, waits: Duration) -> Self {
        self.waits = waits;
        self
    }

    /// None with reduced motion: for what the pages switch off there.
    pub fn calm(mut self) -> Self {
        self.calm = true;
        self
    }

    /// Two gradients of one shape go over into each other too: for one that css lightens with a `filter`, which fades.
    pub fn gradients(mut self) -> Self {
        self.gradients = true;
        self
    }

    /// What it comes with fades in and is gone at once: a `transition` that only css's rule for the new state has.
    pub fn coming(mut self) -> Self {
        self.coming = true;
        self
    }

    fn takes(&self, part: Fading) -> bool {
        self.parts & part as u8 != 0
    }

    pub(crate) fn is_off(&self, cx: &App) -> bool {
        self.calm && cx.reduce_motion()
    }
}

/// Where an element's fading parts stand. It lives in the element's state, so it goes with the element.
#[derive(Default)]
pub(crate) struct StyleFade {
    background: Part<Background>,
    border: Part<Hsla>,
    text: Part<Hsla>,
    /// Whether the text's colour is its own; else it is the one around it.
    owns_text: bool,
    opacity: Part<f32>,
    shadows: Part<Vec<BoxShadow>>,
    painted: Option<Instant>,
    shared: bool,
}

impl StyleFade {
    /// Before its paint an element has the strength and text colour it is at: where the mouse is, and with it the new state, is
    /// known only then.
    pub(crate) fn lay_out(&mut self, style: &mut Style, transition: StyleTransition, window: &Window) {
        if !self.shared && self.painted.is_some() {
            self.go(style, transition, None, true, window);
        }
    }

    /// The style as it looks now, on its way to `style`. Asks for the next frame while it isn't there.
    pub(crate) fn paint(&mut self, style: &mut Style, transition: StyleTransition, id: &GlobalElementId, window: &mut Window) {
        let now = window.frame_time;
        let before = self.painted.replace(now);
        if before == Some(now) && !self.shared {
            // Two elements would send the one state to and fro for ever.
            self.shared = true;
            log::warn!("no transition: two elements have one id, {id:?}");
        }
        if self.shared {
            return;
        }
        let aim = Some(transition);
        let mut moves = self.go(style, transition, aim, before.is_some(), window);
        if transition.takes(Fading::Background) {
            let new = style.background.as_ref().and_then(Fill::color).unwrap_or_default();
            if let Some(shown) = self.background.step(new, aim, now, &mut moves) {
                style.background = Some(shown.into());
            }
        }
        if transition.takes(Fading::Border) {
            let new = style.border_color.unwrap_or_default();
            if let Some(shown) = self.border.step(new, aim, now, &mut moves) {
                style.border_color = Some(shown);
            }
        }
        if transition.takes(Fading::Shadow) {
            let new = std::mem::take(&mut style.box_shadow);
            let shown = self.shadows.step(new.clone(), aim, now, &mut moves);
            style.box_shadow = shown.unwrap_or(new);
        }
        if moves {
            window.request_animation_frame();
        }
    }

    /// What the children are drawn with too.
    fn go(&mut self, style: &mut Style, transition: StyleTransition, aim: Option<StyleTransition>, seen: bool, window: &Window) -> bool {
        let now = window.frame_time;
        let mut moves = false;
        if transition.takes(Fading::Opacity)
            && let Some(shown) = self.opacity.step(style.opacity.unwrap_or(1.0), aim, now, &mut moves)
        {
            style.opacity = Some(shown);
        }
        let own = style.text.color;
        if transition.takes(Fading::Text) && (own.is_some() || self.owns_text) {
            let around = window.text_style_stack.iter().rev().find_map(|style| style.color);
            let around = around.unwrap_or_else(|| window.text_style().color);
            if !self.owns_text && seen {
                self.text = Part { to: Some(around), way: None };
            }
            if let Some(shown) = self.text.step(own.unwrap_or(around), aim, now, &mut moves) {
                style.text.color = Some(shown);
            }
            if aim.is_some() {
                self.owns_text = own.is_some() || self.text.way.is_some();
            }
        }
        moves
    }
}

struct Part<T> {
    to: Option<T>,
    way: Option<Way<T>>,
}

struct Way<T> {
    from: T,
    /// The state it came from, and how much of a whole way it is: css's reversing-adjusted start value and shortening factor.
    back: T,
    share: f32,
    began: Instant,
    lasts: Duration,
    curve: fn(f32) -> f32,
}

impl<T> Default for Part<T> {
    fn default() -> Self {
        Self { to: None, way: None }
    }
}

impl<T> Way<T> {
    fn done(&self, now: Instant) -> f32 {
        let gone = now.saturating_duration_since(self.began);
        if gone >= self.lasts { 1.0 } else { (self.curve)(gone.as_secs_f32() / self.lasts.as_secs_f32()) }
    }
}

impl<T: Mix> Part<T> {
    /// Where it is now, if that isn't `new`. With `aim` it goes to `new` from now on.
    fn step(&mut self, new: T, aim: Option<StyleTransition>, now: Instant, moves: &mut bool) -> Option<T> {
        if self.way.as_ref().is_some_and(|way| now >= way.began + way.lasts) {
            self.way = None;
        }
        if let Some(transition) = aim
            && self.to.as_ref() != Some(&new)
        {
            self.aim(new.clone(), transition, now);
        }
        *moves |= self.way.is_some();
        self.at(now).filter(|shown| *shown != new)
    }

    fn at(&self, now: Instant) -> Option<T> {
        let to = self.to.as_ref()?;
        match &self.way {
            Some(way) => T::mix(&way.from, to, way.done(now)),
            None => Some(to.clone()),
        }
    }

    fn aim(&mut self, new: T, transition: StyleTransition, now: Instant) {
        let from = self.at(now);
        let (before, way) = (self.to.replace(new.clone()), self.way.take());
        let (Some(from), Some(before)) = (from, before) else {
            return;
        };
        let at_once = transition.coming && new.is_nothing() || !transition.gradients && (from.is_gradient() || new.is_gradient());
        if at_once || from.is_like(&new) || T::mix(&from, &new, 0.5).is_none() {
            return;
        }
        let (back, share) = match way {
            Some(way) if way.back == new => (before, (way.done(now) * way.share + 1.0 - way.share).clamp(0.0, 1.0)),
            _ => (from.clone(), 1.0),
        };
        let lasts = transition.lasts.mul_f32(share);
        self.way = Some(Way { from, back, share, began: now + transition.waits, lasts, curve: transition.curve });
    }
}

trait Mix: Clone + PartialEq {
    /// `k` of the way from `a` to `b`; nothing when there are no values between them.
    fn mix(a: &Self, b: &Self, k: f32) -> Option<Self>;

    /// There is nothing of it to see.
    fn is_nothing(&self) -> bool;

    /// Nobody could tell them apart.
    fn is_like(&self, other: &Self) -> bool {
        self == other || self.is_nothing() && other.is_nothing()
    }

    fn is_gradient(&self) -> bool {
        false
    }
}

fn between(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

impl Mix for f32 {
    fn mix(a: &Self, b: &Self, k: f32) -> Option<Self> {
        Some(between(*a, *b, k))
    }

    fn is_nothing(&self) -> bool {
        *self == 0.0
    }
}

impl Mix for Hsla {
    fn mix(a: &Self, b: &Self, k: f32) -> Option<Self> {
        let (from, to) = (Rgba::from(*a), Rgba::from(*b));
        let alpha = between(from.a, to.a, k).clamp(0.0, 1.0);
        if alpha == 0.0 {
            return Some(Hsla { a: 0.0, ..*b });
        }
        let part = |a: f32, b: f32| (between(a * from.a, b * to.a, k) / alpha).clamp(0.0, 1.0);
        Some(Rgba { r: part(from.r, to.r), g: part(from.g, to.g), b: part(from.b, to.b), a: alpha }.into())
    }

    fn is_nothing(&self) -> bool {
        self.a == 0.0
    }
}

impl Mix for Background {
    fn mix(a: &Self, b: &Self, k: f32) -> Option<Self> {
        match (a.tag, b.tag) {
            (BackgroundTag::Solid, BackgroundTag::Solid) => Hsla::mix(&a.solid, &b.solid, k).map(Background::from),
            (BackgroundTag::LinearGradient, BackgroundTag::LinearGradient) if a.gradient_angle_or_pattern_height == b.gradient_angle_or_pattern_height => {
                let mut mixed = *b;
                for (stop, (a, b)) in mixed.colors.iter_mut().zip(a.colors.iter().zip(&b.colors)) {
                    stop.color = Hsla::mix(&a.color, &b.color, k)?;
                    stop.percentage = between(a.percentage, b.percentage, k);
                }
                Some(mixed)
            }
            _ => None,
        }
    }

    fn is_gradient(&self) -> bool {
        self.tag == BackgroundTag::LinearGradient
    }

    fn is_nothing(&self) -> bool {
        self.is_transparent()
    }
}

impl Mix for Vec<BoxShadow> {
    fn mix(a: &Self, b: &Self, k: f32) -> Option<Self> {
        let none = |like: &BoxShadow| BoxShadow { inset: like.inset, ..BoxShadow::new(px(0.), px(0.), Hsla::default()) };
        let pair = |at: usize| match (a.get(at), b.get(at)) {
            (Some(a), Some(b)) => Some((a.clone(), b.clone())),
            (Some(a), None) => Some((a.clone(), none(a))),
            (None, Some(b)) => Some((none(b), b.clone())),
            (None, None) => None,
        };
        (0..a.len().max(b.len()))
            .map(|at| {
                let (a, b) = pair(at)?;
                let long = |a: crate::Pixels, b: crate::Pixels| px(between(a.0, b.0, k));
                (a.inset == b.inset).then_some(BoxShadow {
                    color: Hsla::mix(&a.color, &b.color, k)?,
                    offset: point(long(a.offset.x, b.offset.x), long(a.offset.y, b.offset.y)),
                    blur_radius: px(long(a.blur_radius, b.blur_radius).0.max(0.)),
                    spread_radius: long(a.spread_radius, b.spread_radius),
                    inset: a.inset,
                })
            })
            .collect()
    }

    fn is_nothing(&self) -> bool {
        self.iter().all(|shadow| shadow.color.a == 0.0)
    }
}

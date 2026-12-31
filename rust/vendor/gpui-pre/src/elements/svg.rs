use std::{
    f32::consts::TAU,
    fs,
    hash::{Hash, Hasher},
    path::Path,
    sync::Arc,
    time::Duration,
};

use crate::{
    App, Asset, Bounds, Element, GlobalElementId, Hitbox, InspectorElementId, InteractiveElement,
    Interactivity, LayoutId, Pixels, Point, Radians, SharedString, Size, SpriteAnimation,
    StyleRefinement, Styled, TransformationMatrix, Window, ease_in_out, ease_out_quint, heartbeat,
    linear, point, px, quadratic, radians, size,
};
use gpui_util::ResultExt;

/// An SVG element.
pub struct Svg {
    interactivity: Interactivity,
    transformation: Option<TimedTransformation>,
    path: Option<SharedString>,
    external_path: Option<SharedString>,
    data: Option<Arc<[u8]>>,
    data_path: Option<SharedString>,
    cells: Option<u32>,
}

/// Create a new SVG element.
#[track_caller]
pub fn svg() -> Svg {
    Svg {
        interactivity: Interactivity::new(),
        transformation: None,
        path: None,
        external_path: None,
        data: None,
        data_path: None,
        cells: None,
    }
}

impl Svg {
    /// Set the path to the SVG file for this element.
    pub fn path(mut self, path: impl Into<SharedString>) -> Self {
        self.path = Some(path.into());
        self
    }

    /// Set the path to the SVG file for this element.
    pub fn external_path(mut self, path: impl Into<SharedString>) -> Self {
        self.external_path = Some(path.into());
        self
    }

    /// Set the raw SVG data for this element.
    /// The SVG will be rendered directly from the provided bytes.
    pub fn data(mut self, data: &[u8]) -> Self {
        // Generate a unique deterministic path based on the data hash for caching
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        data.hash(&mut hasher);
        let hash = hasher.finish();
        let path = SharedString::from(format!("__binary_svg__{}", hash));
        self.data = Some(Arc::from(data));
        self.data_path = Some(path);
        self
    }

    /// ORBITERM: a picture of `cells` by `cells` blocks: it is painted round the middle of its place in the size nearest to it
    /// in which each block is a whole number of pixels, so that all of them come out sharp and as large as each other.
    pub fn cells(mut self, cells: u32) -> Self {
        self.cells = Some(cells);
        self
    }

    /// Transform the SVG element with the given transformation.
    /// Note that this won't effect the hitbox or layout of the element, only the rendering.
    pub fn with_transformation(mut self, transformation: Transformation) -> Self {
        self.transformation = Some(transformation.into());
        self
    }

    /// Continuously animate the SVG between two transformations, phase-locked to the
    /// app's shared animation clock like [`crate::Animation::repeat_synced`].
    ///
    /// The SVG is painted once. On later frames the window moves it in the scene it
    /// already has and presents that again, instead of re-rendering this view.
    ///
    /// This replaces [`Self::with_transformation`], and like it doesn't affect layout
    /// or hit testing. The SVG is still clipped and ordered by the bounds of its
    /// starting transformation, so keep its motion close to them.
    pub fn with_timed_transformation(mut self, transformation: TimedTransformation) -> Self {
        self.transformation = Some(transformation);
        self
    }
}

impl Element for Svg {
    type RequestLayoutState = ();
    type PrepaintState = Option<Hitbox>;

    fn id(&self) -> Option<crate::ElementId> {
        self.interactivity.element_id.clone()
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        self.interactivity.source_location()
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let layout_id = self.interactivity.request_layout(
            global_id,
            inspector_id,
            window,
            cx,
            |style, window, cx| window.request_layout(style, None, cx),
        );
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Hitbox> {
        self.interactivity.prepaint(
            global_id,
            inspector_id,
            bounds,
            bounds.size,
            window,
            cx,
            |_, _, hitbox, _, _| hitbox,
        )
    }

    fn paint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        hitbox: &mut Option<Hitbox>,
        window: &mut Window,
        cx: &mut App,
    ) where
        Self: Sized,
    {
        self.interactivity.paint(
            global_id,
            inspector_id,
            bounds,
            hitbox.as_ref(),
            window,
            cx,
            |style, window, cx| {
                let scale_factor = window.scale_factor();
                // ORBITERM: see `cells`.
                let bounds = self.cells.map_or(bounds, |cells| on_whole_pixels(bounds, cells, scale_factor));
                let center = bounds.center();
                let animation = self
                    .transformation
                    .filter(|timed| timed.is_animated() && (timed.always || !cx.reduce_motion()))
                    .map(|timed| SpriteAnimation::new(timed, center, scale_factor));
                // Without an animation, such as with reduced motion, the SVG is
                // drawn at its starting transformation.
                let pose = self.transformation.map(|timed| timed.from);
                let transformation = pose
                    .map(|pose| pose.into_matrix(center, scale_factor))
                    .unwrap_or_default();
                // The scene applies an animated sprite's alpha before each present,
                // on top of the color it is inserted with.
                let alpha = match animation {
                    Some(_) => 1.,
                    None => pose.map_or(1., |pose| pose.alpha_factor()),
                };

                if let Some((data, path)) = self.data.as_ref().zip(self.data_path.as_ref()) {
                    // ORBITERM: a picture of blocks stands for a sign of the text and takes its colour.
                    let inherited = self.cells.map(|_| window.text_style().color);
                    if let Some(color) = style.text.color.or(inherited) {
                        window
                            .paint_animated_svg(
                                bounds,
                                path.clone(),
                                Some(&**data),
                                transformation,
                                animation,
                                color.opacity(alpha),
                                cx,
                            )
                            .log_err();
                    }
                } else if let Some((path, color)) =
                    self.external_path.as_ref().zip(style.text.color)
                {
                    let Some(bytes) = window
                        .use_asset::<SvgAsset>(path, cx)
                        .and_then(|asset| asset.log_err())
                    else {
                        return;
                    };

                    window
                        .paint_animated_svg(
                            bounds,
                            path.clone(),
                            Some(&bytes),
                            transformation,
                            animation,
                            color.opacity(alpha),
                            cx,
                        )
                        .log_err();
                } else if let Some((path, color)) = self.path.as_ref().zip(style.text.color) {
                    window
                        .paint_animated_svg(
                            bounds,
                            path.clone(),
                            None,
                            transformation,
                            animation,
                            color.opacity(alpha),
                            cx,
                        )
                        .log_err();
                }
            },
        )
    }
}

impl Styled for Svg {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.interactivity.base_style
    }
}

impl InteractiveElement for Svg {
    fn interactivity(&mut self) -> &mut Interactivity {
        &mut self.interactivity
    }
}

/// ORBITERM: the square round the middle of `bounds` whose `cells` are whole pixels each. One that is nearly as near to the next
/// size gets the larger one.
fn on_whole_pixels(bounds: Bounds<Pixels>, cells: u32, scale: f32) -> Bounds<Pixels> {
    let given = f32::from(bounds.size.width.min(bounds.size.height)) * scale / cells as f32;
    let side = (given + 0.2).round().max(1.0) * cells as f32;
    let start = |middle: Pixels| px((f32::from(middle) * scale - side / 2.0).round() / scale);
    let middle = bounds.center();
    Bounds::new(point(start(middle.x), start(middle.y)), size(px(side / scale), px(side / scale)))
}

/// A transformation to apply to an SVG element.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transformation {
    scale: Size<f32>,
    translate: Point<Pixels>,
    rotate: Radians,
    alpha: f32,
}

impl Default for Transformation {
    fn default() -> Self {
        Self {
            scale: size(1.0, 1.0),
            translate: point(px(0.0), px(0.0)),
            rotate: radians(0.0),
            alpha: 1.0,
        }
    }
}

impl Transformation {
    /// Create a new Transformation with the specified scale along each axis.
    pub fn scale(scale: Size<f32>) -> Self {
        Self {
            scale,
            ..Self::default()
        }
    }

    /// Create a new Transformation with the specified translation.
    pub fn translate(translate: Point<Pixels>) -> Self {
        Self {
            translate,
            ..Self::default()
        }
    }

    /// Create a new Transformation with the specified rotation in radians.
    pub fn rotate(rotate: impl Into<Radians>) -> Self {
        let rotate = rotate.into();
        Self {
            rotate,
            ..Self::default()
        }
    }

    /// Create a new Transformation that multiplies the SVG's alpha by `alpha`.
    pub fn alpha(alpha: f32) -> Self {
        Self {
            alpha,
            ..Self::default()
        }
    }

    /// Update the alpha factor of this transformation. Unlike an element's
    /// opacity, this only applies to the SVG itself.
    pub fn with_alpha(mut self, alpha: f32) -> Self {
        self.alpha = alpha;
        self
    }

    pub(crate) fn translation(&self) -> Point<Pixels> {
        self.translate
    }

    pub(crate) fn alpha_factor(&self) -> f32 {
        self.alpha
    }

    /// Update the scaling factor of this transformation.
    pub fn with_scaling(mut self, scale: Size<f32>) -> Self {
        self.scale = scale;
        self
    }

    /// Update the translation value of this transformation.
    pub fn with_translation(mut self, translate: Point<Pixels>) -> Self {
        self.translate = translate;
        self
    }

    /// Update the rotation angle of this transformation.
    pub fn with_rotation(mut self, rotate: impl Into<Radians>) -> Self {
        self.rotate = rotate.into();
        self
    }

    pub(crate) fn into_matrix(
        self,
        center: Point<Pixels>,
        scale_factor: f32,
    ) -> TransformationMatrix {
        //Note: if you read this as a sequence of matrix multiplications, start from the bottom
        TransformationMatrix::unit()
            .translate(center.scale(scale_factor) + self.translate.scale(scale_factor))
            .rotate(self.rotate)
            .scale(self.scale)
            .translate(center.scale(-scale_factor))
    }
}

/// How a value's rate of change varies over one pass of a [`TimedTransformation`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Easing {
    /// A constant rate.
    #[default]
    Linear,
    /// Starts slowly and accelerates.
    Quadratic,
    /// Starts and ends slowly, and speeds up in the middle.
    EaseInOut,
    // HERDR: cubic easing curves for mod SVG animations.
    /// Starts slowly and accelerates cubically.
    EaseInCubic,
    /// Starts quickly and decelerates cubically.
    EaseOutCubic,
    /// Starts and ends slowly, with a cubic curve on each half.
    EaseInOutCubic,
    /// Starts quickly and decelerates to a stop.
    EaseOutQuint,
    /// Two quick beats, a strong one then a weaker one, followed by a rest.
    /// Unlike the other easings it ends where it started, so the value
    /// reaches `to` at the first beat and is back at `from` by the end.
    Heartbeat,
}

impl Easing {
    fn apply(self, delta: f32) -> f32 {
        match self {
            Easing::Linear => linear(delta),
            Easing::Quadratic => quadratic(delta),
            Easing::EaseInOut => ease_in_out(delta),
            Easing::EaseInCubic => delta.powi(3),
            Easing::EaseOutCubic => 1.0 - (1.0 - delta).powi(3),
            Easing::EaseInOutCubic if delta < 0.5 => 4.0 * delta.powi(3),
            Easing::EaseInOutCubic => 1.0 - (-2.0 * delta + 2.0).powi(3) / 2.0,
            Easing::EaseOutQuint => ease_out_quint()(delta),
            Easing::Heartbeat => heartbeat(delta),
        }
    }
}

/// A [`Transformation`] that repeatedly moves from one pose to another over a
/// period, for [`Svg::with_timed_transformation`].
///
/// Each value of the transformation has its own [`Easing`], so for example an
/// SVG can grow quickly at first while fading at a constant rate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimedTransformation {
    period: Duration,
    from: Transformation,
    to: Transformation,
    scale_easing: Easing,
    translation_easing: Easing,
    rotation_easing: Easing,
    alpha_easing: Easing,
    alternate: bool,
    min_frame_interval: Option<Duration>,
    // ORBITERM: goes on under reduced motion.
    always: bool,
    // ORBITERM: moves one time, begun then on the animations' clock.
    once: Option<Duration>,
    // ORBITERM: goes round this ellipse too (its half axes).
    ellipse: Option<(f32, f32)>,
}

impl TimedTransformation {
    /// ORBITERM: the poses it goes from and to.
    pub(crate) fn ends(&self) -> [Transformation; 2] {
        [self.from, self.to]
    }

    /// Create a timed transformation that repeats every `period`. It animates
    /// nothing until [`Self::from`] and [`Self::to`] differ.
    pub fn new(period: Duration) -> Self {
        Self {
            period,
            from: Transformation::default(),
            to: Transformation::default(),
            scale_easing: Easing::Linear,
            translation_easing: Easing::Linear,
            rotation_easing: Easing::Linear,
            alpha_easing: Easing::Linear,
            alternate: false,
            min_frame_interval: None,
            always: false,
            once: None,
            ellipse: None,
        }
    }

    /// ORBITERM: moves one time and stays there; it has to be painted anew without this when it is over. It began then by
    /// `App::animation_time`.
    pub fn once(began: Duration, lasts: Duration) -> Self {
        Self { once: Some(began), always: true, ..Self::new(lasts) }
    }

    /// Create a timed transformation that turns `from` clockwise, one full
    /// turn per `period`.
    pub fn rotation(period: Duration, from: Transformation) -> Self {
        Self::new(period)
            .from(from)
            .to(from.with_rotation(radians(from.rotate.0 + TAU)))
    }

    pub(crate) fn is_animated(&self) -> bool {
        !self.period.is_zero() && (self.from != self.to || self.ellipse.is_some())
    }

    /// Set the transformation at the start of each period.
    pub fn from(mut self, transformation: Transformation) -> Self {
        self.from = transformation;
        self
    }

    /// Set the transformation reached at the end of each period.
    pub fn to(mut self, transformation: Transformation) -> Self {
        self.to = transformation;
        self
    }

    /// Set the easing of every value.
    pub fn with_easing(mut self, easing: Easing) -> Self {
        self.scale_easing = easing;
        self.translation_easing = easing;
        self.rotation_easing = easing;
        self.alpha_easing = easing;
        self
    }

    /// Set the easing of the scale.
    pub fn with_scale_easing(mut self, easing: Easing) -> Self {
        self.scale_easing = easing;
        self
    }

    /// Set the easing of the translation.
    pub fn with_translation_easing(mut self, easing: Easing) -> Self {
        self.translation_easing = easing;
        self
    }

    /// Set the easing of the rotation.
    pub fn with_rotation_easing(mut self, easing: Easing) -> Self {
        self.rotation_easing = easing;
        self
    }

    /// Set the easing of the alpha.
    pub fn with_alpha_easing(mut self, easing: Easing) -> Self {
        self.alpha_easing = easing;
        self
    }

    /// Move from the start to the end and back again within each period,
    /// instead of jumping back to the start.
    pub fn alternate(mut self) -> Self {
        self.alternate = true;
        self
    }

    /// ORBITERM: moves with reduced motion too, as css animations without a
    /// `prefers-reduced-motion` rule do.
    pub fn always(mut self) -> Self {
        self.always = true;
        self
    }

    /// ORBITERM: goes once round an ellipse with these half axes in each period,
    /// at an even pace, clockwise from its left end, as a css or SVG motion path
    /// does. The element stands at the ellipse's left end.
    pub fn round_ellipse(mut self, rx: Pixels, ry: Pixels) -> Self {
        self.ellipse = Some((rx.0, ry.0));
        self
    }

    /// Present at most `max_fps` frames per second while nothing but timed
    /// transformations needs a frame. The least restrictive limit in a window
    /// wins. Values that are not finite and positive are ignored.
    pub fn with_max_fps(mut self, max_fps: f32) -> Self {
        if max_fps.is_finite() && max_fps > 0.0 {
            self.min_frame_interval = Some(Duration::from_secs_f64(1.0 / max_fps as f64));
        }
        self
    }

    pub(crate) fn min_frame_interval(&self) -> Option<Duration> {
        self.min_frame_interval
    }

    /// The transformation `elapsed` time after the animation clock started.
    pub(crate) fn at(&self, elapsed: Duration) -> Transformation {
        let period_nanos = self.period.as_nanos();
        if period_nanos == 0 {
            return self.from;
        }
        let mut delta = Duration::from_nanos((elapsed.as_nanos() % period_nanos) as u64)
            .as_secs_f32()
            / self.period.as_secs_f32();
        if let Some(began) = self.once {
            delta = (elapsed.saturating_sub(began).as_secs_f32() / self.period.as_secs_f32()).min(1.0);
        }
        if self.alternate {
            delta = 1.0 - (2.0 * delta - 1.0).abs();
        }

        let interpolate =
            |from: f32, to: f32, easing: Easing| from + (to - from) * easing.apply(delta);
        let (from, to) = (self.from, self.to);
        let round = self
            .ellipse
            .map_or((0.0, 0.0), |axes| along_ellipse(axes, delta));
        Transformation {
            scale: size(
                interpolate(from.scale.width, to.scale.width, self.scale_easing),
                interpolate(from.scale.height, to.scale.height, self.scale_easing),
            ),
            translate: point(
                px(round.0
                    + interpolate(
                        from.translate.x.0,
                        to.translate.x.0,
                        self.translation_easing,
                    )),
                px(round.1
                    + interpolate(
                        from.translate.y.0,
                        to.translate.y.0,
                        self.translation_easing,
                    )),
            ),
            rotate: radians(interpolate(
                from.rotate.0,
                to.rotate.0,
                self.rotation_easing,
            )),
            alpha: interpolate(from.alpha, to.alpha, self.alpha_easing),
        }
    }
}

/// ORBITERM: how far from an ellipse's left end the point is that has gone `part` of the way round it, clockwise.
fn along_ellipse((rx, ry): (f32, f32), part: f32) -> (f32, f32) {
    const STEPS: usize = 96;
    let at = |i: f32| {
        let turn = TAU * i / STEPS as f32;
        (rx * (1.0 - turn.cos()), -ry * turn.sin())
    };
    let long = |i: usize| {
        let (a, b) = (at(i as f32), at(i as f32 + 1.0));
        (b.0 - a.0).hypot(b.1 - a.1)
    };
    let mut left = part * (0..STEPS).map(long).sum::<f32>();
    for i in 0..STEPS {
        let step = long(i);
        if left <= step {
            return at(i as f32 + left / step.max(1e-6));
        }
        left -= step;
    }
    (0.0, 0.0)
}

impl From<Transformation> for TimedTransformation {
    /// A timed transformation that stays at `transformation`.
    fn from(transformation: Transformation) -> Self {
        Self::new(Duration::ZERO)
            .from(transformation)
            .to(transformation)
    }
}

enum SvgAsset {}

impl Asset for SvgAsset {
    type Source = SharedString;
    type Output = Result<Arc<[u8]>, Arc<std::io::Error>>;

    fn load(
        source: Self::Source,
        _cx: &mut App,
    ) -> impl Future<Output = Self::Output> + Send + 'static {
        async move {
            let bytes = fs::read(Path::new(source.as_ref())).map_err(|e| Arc::new(e))?;
            let bytes = Arc::from(bytes);
            Ok(bytes)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, f32::consts::FRAC_PI_2, rc::Rc, time::Duration};

    use crate::{
        Context, Easing, IntoElement, Render, SpriteAnimationId, Styled, TestAppContext,
        TimedTransformation, Transformation, VisualTestContext, Window, div, prelude::*, px, red,
        size, svg,
    };

    const SQUARE_SVG: &[u8] =
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="8" height="16"/></svg>"#;

    struct AnimatedSvgView {
        transformation: TimedTransformation,
        renders: Rc<Cell<usize>>,
    }

    impl Render for AnimatedSvgView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            self.renders.set(self.renders.get() + 1);
            div().child(
                svg()
                    .data(SQUARE_SVG)
                    .size(px(16.))
                    .text_color(red())
                    .with_timed_transformation(self.transformation),
            )
        }
    }

    struct Pose {
        rotation_scale: [[f32; 2]; 2],
        center_offset: [f32; 2],
        alpha: f32,
    }

    /// Opens a window showing `transformation` and returns a function that
    /// delivers a frame `advance` later and reports the animated sprite's pose,
    /// along with the number of times the view has rendered.
    fn animate(
        transformation: TimedTransformation,
        cx: &mut TestAppContext,
    ) -> (impl FnMut(Duration) -> Pose, Rc<Cell<usize>>) {
        let renders = Rc::new(Cell::new(0));
        let (_, cx) = cx.add_window_view({
            let renders = renders.clone();
            move |_, _| AnimatedSvgView {
                transformation,
                renders,
            }
        });
        cx.run_until_parked();
        let cx: &mut VisualTestContext = cx;
        let pose_after = move |advance: Duration| {
            cx.executor().advance_clock(advance);
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.advance_scene_animations(cx);
                let sprite = window
                    .rendered_frame
                    .scene
                    .monochrome_sprites
                    .iter()
                    .find(|sprite| sprite.animation != SpriteAnimationId::NONE)
                    .expect("the SVG should be painted as an animated sprite");
                let center = sprite.bounds.center();
                let [[a, b], [c, d]] = sprite.transformation.rotation_scale;
                let [x, y] = sprite.transformation.translation;
                Pose {
                    rotation_scale: sprite.transformation.rotation_scale,
                    center_offset: [
                        a * center.x.0 + b * center.y.0 + x - center.x.0,
                        c * center.x.0 + d * center.y.0 + y - center.y.0,
                    ],
                    alpha: sprite.color.a,
                }
            })
        };
        (pose_after, renders)
    }

    #[crate::test]
    fn test_rotation_advances_without_rerendering(cx: &mut TestAppContext) {
        let (mut pose_after, renders) = animate(
            TimedTransformation::rotation(Duration::from_secs(1), Transformation::default()),
            cx,
        );
        let renders_before_frames = renders.get();

        for quarter in 0..4 {
            let pose = pose_after(if quarter == 0 {
                Duration::ZERO
            } else {
                Duration::from_millis(250)
            });
            let (sin, cos) = (quarter as f32 * FRAC_PI_2).sin_cos();
            let expected = [[cos, -sin], [sin, cos]];
            for (actual, expected) in pose
                .rotation_scale
                .as_flattened()
                .iter()
                .zip(expected.as_flattened())
            {
                assert!((actual - expected).abs() < 1e-5, "quarter {quarter}");
            }
            assert!(pose.center_offset.iter().all(|offset| offset.abs() < 1e-3));
        }
        assert_eq!(renders.get(), renders_before_frames);
    }

    #[crate::test]
    fn test_timed_transformation_eases_each_value_separately(cx: &mut TestAppContext) {
        let (mut pose_after, renders) = animate(
            TimedTransformation::new(Duration::from_secs(1))
                .from(Transformation::alpha(0.4))
                .to(Transformation::scale(size(1.5, 1.5)).with_alpha(0.))
                .with_scale_easing(Easing::EaseOutQuint),
            cx,
        );
        let renders_before_frames = renders.get();

        let pose = pose_after(Duration::ZERO);
        assert!((pose.rotation_scale[0][0] - 1.).abs() < 1e-5);
        assert!((pose.alpha - 0.4).abs() < 1e-5);

        // Halfway through, the scale has eased most of the way out while the
        // alpha has faded exactly half.
        let pose = pose_after(Duration::from_millis(500));
        assert!((pose.rotation_scale[0][0] - (1. + 0.5 * (1. - 0.5f32.powi(5)))).abs() < 1e-5);
        assert!((pose.alpha - 0.2).abs() < 1e-5);
        assert_eq!(renders.get(), renders_before_frames);
    }

    #[crate::test]
    fn test_heartbeat_returns_to_its_start(cx: &mut TestAppContext) {
        let (mut pose_after, _) = animate(
            TimedTransformation::new(Duration::from_secs(1))
                .to(Transformation::scale(size(1.12, 1.12)))
                .with_scale_easing(Easing::Heartbeat),
            cx,
        );

        assert!((pose_after(Duration::ZERO).rotation_scale[0][0] - 1.).abs() < 1e-3);
        assert!((pose_after(Duration::from_millis(200)).rotation_scale[0][0] - 1.12).abs() < 1e-3);
        // Each call advances the clock further, to 400ms and then 999ms.
        let second_beat = pose_after(Duration::from_millis(200)).rotation_scale[0][0];
        assert!(second_beat > 1.05 && second_beat < 1.09);
        assert!((pose_after(Duration::from_millis(599)).rotation_scale[0][0] - 1.).abs() < 1e-3);
    }

    #[crate::test]
    fn test_scene_presents_as_often_as_its_least_capped_animation(cx: &mut TestAppContext) {
        let spin = TimedTransformation::rotation(Duration::from_secs(1), Transformation::default());
        let (_, cx) = cx.add_window_view(move |_, _| CappedView { spin });
        cx.run_until_parked();
        cx.update(|window, _| {
            assert_eq!(
                window.rendered_frame.scene.animation_frame_interval(),
                Some(Duration::from_millis(50))
            );
        });
    }

    struct CappedView {
        spin: TimedTransformation,
    }

    impl Render for CappedView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            let icon = || svg().data(SQUARE_SVG).size(px(16.)).text_color(red());
            div()
                .child(icon().with_timed_transformation(self.spin.with_max_fps(10.)))
                .child(icon().with_timed_transformation(self.spin.with_max_fps(20.)))
                .child(icon().with_transformation(Transformation::alpha(0.5)))
        }
    }
}

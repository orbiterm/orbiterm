//! A flame as an element: it lights itself while it is on the screen and stops when it is not.

use crate::gpu::{Card, Draw, Painter};
use crate::{Dress, Look, look, maths};
use gpui::prelude::*;
use gpui::*;
use orbiterm_gpu::clock::FrameClock;
use orbiterm_gpu::{Gpu, Screen, picture};
use smallvec::SmallVec;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

/// The rate the pages' flames draw at (their animation frames).
const FPS: f32 = 60.0;
/// The pages' 13px text is one rem here.
const CSS_PX_PER_REM: f32 = 12.5;

static FRAMES: AtomicU64 = AtomicU64::new(0);

/// How many frames all the flames have drawn so far (for seeing that nothing draws while nothing is shown).
pub fn frames_drawn() -> u64 {
    FRAMES.load(Ordering::Relaxed)
}

/// How high the flames reach, in CSS pixels, `ms` after they were lit.
type Reach = Rc<dyn Fn(f32) -> f32>;

#[derive(Clone)]
struct Params {
    hot: bool,
    reach: f32,
    reach_at: Option<Reach>,
    scale: f32,
    life: Option<f32>,
    mound: bool,
    dress: Dress,
    at: Option<f32>,
    seed: Option<f32>,
}

/// Flames burning up from the foot of the box they are put in (`relative`, flames behind the content: add this first).
/// `hot`: the blue-white flame, taller, with more embers. `reach`: how high the tongues rise, in CSS pixels, and `scale` the
/// size of their detail (fire.js `burn`).
#[derive(IntoElement)]
pub struct Flame {
    id: ElementId,
    params: Params,
}

pub fn flame(id: impl Into<ElementId>, hot: bool, reach: f32, scale: f32) -> Flame {
    let params = Params { hot, reach, reach_at: None, scale, life: None, mound: false, dress: Dress { opacity: 1.0, ..Dress::default() }, at: None, seed: None };
    Flame { id: id.into(), params }
}

impl Flame {
    /// It dies down and goes out after this many milliseconds (it burns on without).
    pub fn life(mut self, ms: f32) -> Self {
        self.params.life = Some(ms);
        self
    }
    /// A fire of its own, tallest in the middle and nothing at the sides.
    pub fn mound(mut self) -> Self {
        self.params.mound = true;
        self
    }
    /// The reach, worked out again each frame from the milliseconds since it was lit.
    pub fn reach_over(mut self, reach: impl Fn(f32) -> f32 + 'static) -> Self {
        self.params.reach_at = Some(Rc::new(reach));
        self
    }
    pub fn opacity(mut self, opacity: f32) -> Self {
        self.params.dress.opacity = opacity;
        self
    }
    /// Fades the top: transparent at the top, whole at this share of the height.
    pub fn fade_top(mut self, share: f32) -> Self {
        self.params.dress.mask = share;
        self
    }
    /// Rounded corners, in CSS pixels.
    pub fn rounded(mut self, css_px: f32) -> Self {
        self.params.dress.radius = css_px;
        self
    }
    /// Where in the noise it starts (it is random: no two cards burn alike) and, for looking, the one moment to draw, in ms.
    pub fn frozen(mut self, seed: f32, ms: f32) -> Self {
        self.params.seed = Some(seed);
        self.params.at = Some(ms);
        self
    }
}

impl RenderOnce for Flame {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // The pages light nothing when less motion is asked for.
        if cx.reduce_motion() {
            return div().into_any_element();
        }
        let params = self.params;
        let seed = params.seed;
        let burn = window.use_keyed_state(self.id, cx, move |window, cx| Burn::new(seed, window, cx));
        burn.update(cx, |b, _| b.params = params);
        div().absolute().inset_0().child(burn).into_any_element()
    }
}

/// What draws the picture.
enum Way {
    /// Not asked for yet.
    Idle,
    Loading,
    Card { painter: Arc<Painter>, screen: Screen, card: Card },
    /// No graphics card, or it failed: one still picture from the processor.
    Still,
}

struct Burn {
    params: Params,
    start: Instant,
    seed: f32,
    way: Way,
    /// Where the canvas is, in canvas pixels, and the CSS pixel's size in points.
    canvas: (u32, u32),
    /// Canvas pixels to a CSS pixel: the display's, at most 2.
    per: f32,
    visible: bool,
    done: bool,
    drawn: bool,
    clock: Option<FrameClock>,
    still: Option<(Arc<RenderImage>, (u32, u32, bool))>,
    old: Vec<Arc<RenderImage>>,
}

impl Burn {
    fn new(seed: Option<f32>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let seed = seed.unwrap_or_else(|| {
            let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
            (n % 10_000) as f32 / 100.0
        });
        let clock = FrameClock::start(window, cx, FPS, |b: &Burn| b.runs(), |b, _, _, cx| b.tick(cx));
        Burn {
            params: Params { hot: false, reach: 0.0, reach_at: None, scale: 1.0, life: None, mound: false, dress: Dress::default(), at: None, seed: None },
            start: Instant::now(),
            seed,
            way: Way::Idle,
            canvas: (0, 0),
            per: 1.0,
            visible: false,
            done: false,
            drawn: false,
            clock: Some(clock),
            still: None,
            old: Vec::new(),
        }
    }

    fn runs(&self) -> bool {
        self.visible && !self.done && self.canvas.0 > 0 && matches!(self.way, Way::Card { .. }) && !(self.params.at.is_some() && self.drawn)
    }

    /// Called as the flame is laid out: where it is and whether any of it is in the window's view.
    fn sight(&mut self, bounds: Bounds<Pixels>, visible: bool, window: &Window, cx: &mut Context<Self>) {
        let css = window.rem_size().as_f32() / CSS_PX_PER_REM;
        let res = window.scale_factor().min(2.0);
        let canvas = ((bounds.size.width.as_f32() / css * res).round().max(1.0) as u32, (bounds.size.height.as_f32() / css * res).round().max(1.0) as u32);
        let visible = visible && bounds.size.width > px(0.0) && bounds.size.height > px(0.0);
        let changed = canvas != self.canvas;
        self.canvas = canvas;
        self.per = res;
        if visible != self.visible {
            self.visible = visible;
            if !visible {
                if let Way::Card { screen, .. } = &self.way {
                    screen.release();
                }
            }
        }
        if visible && matches!(self.way, Way::Idle) && !self.done {
            self.way = Way::Loading;
            cx.spawn(async move |this, cx| {
                let found = match Gpu::get_async().await {
                    Ok(gpu) if !gpu.software => {
                        let g = gpu.clone();
                        let painter = orbiterm_gpu::background(move || Painter::get(&g)).await;
                        Some((gpu, painter))
                    }
                    _ => None,
                };
                let _ = this.update(cx, |b, cx| {
                    b.way = match found {
                        Some((gpu, painter)) => match Screen::new(&gpu, b.canvas.0, b.canvas.1) {
                            Ok(screen) => {
                                screen.notify_view(cx);
                                let card = painter.card();
                                Way::Card { painter, screen, card }
                            }
                            Err(_) => Way::Still,
                        },
                        None => Way::Still,
                    };
                    cx.notify();
                    if b.params.at.is_some() {
                        b.tick(cx);
                    } else if let Some(c) = &b.clock {
                        c.wake();
                    }
                });
            })
            .detach();
        }
        if matches!(self.way, Way::Still) && changed {
            cx.notify();
        }
        if visible || changed {
            if let Some(c) = &self.clock {
                c.wake();
            }
        }
    }

    fn ms(&self) -> f32 {
        self.params.at.unwrap_or_else(|| self.start.elapsed().as_secs_f32() * 1000.0)
    }

    /// How far it has caught: in 0.6 s, and with a life it dies down over its last 1.4 s.
    fn caught(&self, ms: f32) -> f32 {
        (ms / 600.0).min(1.0) * self.params.life.map_or(1.0, |life| ((life - ms) / 1400.0).clamp(0.0, 1.0))
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let ms = self.ms();
        if self.params.life.is_some_and(|life| ms >= life) {
            self.done = true;
            self.way = Way::Idle;
            cx.notify();
            return;
        }
        let res = self.canvas;
        let p = &self.params;
        let Way::Card { painter, screen, card, .. } = &self.way else { return };
        if screen.size() != res {
            let _ = screen.resize(res.0, res.1);
        }
        let look: &Look = look(p.hot);
        // The reach and the tongues are asked for in CSS pixels; the canvas has `per` pixels to each.
        let per = self.per;
        let reach = p.reach_at.as_ref().map_or(p.reach, |f| f(ms)) * per * look.tall;
        let t = self.seed + ms / 1000.0;
        let draw = Draw { look, reach: [reach, 0.0, 0.0], mound: p.mound, scale: p.scale * per, t, k: self.caught(ms), dress: Dress { radius: p.dress.radius * per, ..p.dress } };
        if painter.draw(screen, card, &draw) {
            self.drawn = true;
            FRAMES.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl Burn {
    /// One still picture, for a computer whose graphics card can't be used: the fire as it burns a moment after it caught.
    fn still_picture(&mut self) -> Option<AnyElement> {
        let (w, h) = self.canvas;
        let key = (w, h, self.params.hot);
        if w == 0 || h == 0 {
            return None;
        }
        if self.still.as_ref().is_none_or(|s| s.1 != key) {
            let p = &self.params;
            let per = self.per;
            let reach = p.reach_at.as_ref().map_or(p.reach, |f| f(600.0)) * per;
            let mut image = maths::still(w, h, reach, p.scale * per, look(p.hot), self.seed + 1.0, p.mound, Dress { radius: p.dress.radius * per, ..p.dress });
            for px in image.pixels_mut() {
                px.0.swap(0, 2);
            }
            let made = Arc::new(RenderImage::new(SmallVec::from_elem(image::Frame::new(image), 1)));
            if let Some((old, _)) = self.still.replace((made, key)) {
                self.old.push(old);
            }
        }
        let shown = self.still.as_ref()?.0.clone();
        Some(img(ImageSource::Render(shown)).size_full().into_any_element())
    }
}

impl Render for Burn {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for old in self.old.drain(..) {
            let _ = window.drop_image(old);
        }
        let me = cx.entity();
        let sight = canvas(
            move |bounds, window, cx| {
                let visible = window.content_mask().bounds.intersects(&bounds);
                me.update(cx, |b, cx| b.sight(bounds, visible, window, cx));
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let body = match &self.way {
            Way::Card { screen, .. } => Some(picture(screen).size_full().into_any_element()),
            Way::Still => self.still_picture(),
            _ => None,
        };
        div().relative().size_full().child(sight).children(body)
    }
}

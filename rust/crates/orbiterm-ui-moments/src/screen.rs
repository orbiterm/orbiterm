//! What takes the whole screen: the level-up and rank-up takeover (`fanfare.rs`), the badge reveal (`reveal.rs`), the flames
//! along the edges (`blaze.rs`). Sizes follow the screen as the page's `vw` and `vh` do; frames are asked for only while it is up.

use crate::blaze::{self, Blaze};
use crate::confetti::Confetti;
use crate::ease::ease;
use crate::levelup::{Kind, Takeover};
use crate::model::Moments;
use crate::pointer::Pointer;
use crate::sparks::Sparks;
use crate::words::{Look, Pose, Shelf};
use crate::{fanfare, reveal};
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::shape::upper;
use smallvec::SmallVec;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

/// A frame of the page's animations, which its particles are counted in.
pub const STEP_MS: f32 = 16.7;

/// A repeatable random number in 0..1 from a seed and two counters.
pub fn rnd(seed: u64, a: u64, b: u64) -> f32 {
    let mut x = seed ^ a.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ b.wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    x ^= x >> 33;
    x = x.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    x ^= x >> 33;
    x = x.wrapping_mul(0xC4CE_B9FE_1A85_EC53);
    x ^= x >> 33;
    (x >> 40) as f32 / (1u64 << 24) as f32
}

/// Random numbers one after the other.
pub struct Dice(pub u64, u64);

impl Dice {
    pub fn new(seed: u64) -> Dice {
        Dice(seed, 0)
    }

    pub fn roll(&mut self) -> f32 {
        self.1 += 1;
        rnd(self.0, self.1, 5)
    }
}

/// A round light, strongest in the middle.
pub fn light(window: &mut Window, mid: Point<Pixels>, radius: Pixels, color: Hsla) {
    let r = radius * 0.35;
    window.paint_drop_shadows(Bounds::new(point(mid.x - r, mid.y - r), size(r * 2.0, r * 2.0)), Corners::all(r), &[glow(color, radius * 0.8)]);
}

/// A glow round a shape.
pub fn glow(color: Hsla, blur: Pixels) -> BoxShadow {
    BoxShadow { color, offset: point(px(0.0), px(0.0)), blur_radius: blur, spread_radius: px(0.0), inset: false }
}

/// Turned rectangles or streaks of one colour as one path.
pub fn bars(window: &mut Window, color: Hsla, all: impl Iterator<Item = [Point<Pixels>; 4]>) {
    let mut path = PathBuilder::fill();
    let mut any = false;
    for [a, b, c, d] in all {
        any = true;
        path.move_to(a);
        path.line_to(b);
        path.line_to(c);
        path.line_to(d);
        path.close();
    }
    if any && let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// What a takeover carries from frame to frame.
pub struct Running {
    seed: u64,
    pub confetti: Rc<RefCell<Confetti>>,
    pub sparks: Rc<RefCell<Sparks>>,
    pub band: Option<Arc<RenderImage>>,
    pub shelf: Shelf,
}

pub struct Screen {
    moments: Entity<Moments>,
    running: Vec<Running>,
    noise: Option<Arc<RenderImage>>,
    blaze: Blaze,
    pointer: Pointer,
    _watch: Subscription,
}

impl Screen {
    pub fn new(moments: Entity<Moments>, cx: &mut Context<Self>) -> Self {
        let watch = cx.observe(&moments, |_, _, cx| cx.notify());
        Self { moments, running: Vec::new(), noise: None, blaze: Blaze::default(), pointer: Pointer::default(), _watch: watch }
    }

    fn running(&mut self, tk: &Takeover, cx: &App) -> &mut Running {
        let i = self.running.iter().position(|r| r.seed == tk.seed).unwrap_or_else(|| {
            let band = match tk.kind {
                Kind::Level { to, rank_up: true, .. } => orbiterm_ui::headband::headband(to, cx),
                _ => None,
            };
            self.running.push(Running { seed: tk.seed, confetti: Rc::new(RefCell::new(Confetti::new(tk.seed))), sparks: Rc::new(RefCell::new(Sparks::new(tk.seed))), band, shelf: Shelf::default() });
            self.running.len() - 1
        });
        &mut self.running[i]
    }
}

impl Render for Screen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.blaze.look(window);
        let p = &self.moments.read(cx).progress;
        let (takeover, leaving, flames) = (p.takeover.clone(), p.leaving.clone(), p.flames);
        let handle = self.moments.read(cx).world.me.handle.clone();
        if flames.is_some() {
            blaze::keep(|s: &mut Self| &mut s.blaze, |s, cx| s.moments.read(cx).progress.flames, self, cx);
        }
        let strips = self.blaze.strips.clone();
        let root = div().size_full().relative().overflow_hidden().text_selectable(false);
        // No pointer over a takeover that takes no click yet.
        self.pointer.want_hidden(takeover.as_ref().is_some_and(|tk| !tk.free) && window.is_window_active());
        let Some(tk) = takeover else {
            if !self.running.is_empty() {
                crate::badges().rest();
            }
            self.running.clear();
            return root
                .child(canvas(|_, _, _| {}, move |b, _, window, _| {
                    for s in &strips {
                        s.paint(b.origin, window);
                    }
                }).size_full())
                .into_any_element();
        };
        window.request_animation_frame();
        self.running.retain(|r| r.seed == tk.seed || leaving.as_ref().is_some_and(|l| l.seed == r.seed));
        let moments = self.moments.clone();
        let screen = window.viewport_size();
        let mut layers: Vec<AnyElement> = Vec::new();
        for t in [Some(&tk), leaving.as_ref()].into_iter().flatten() {
            layers.push(match &t.kind {
                Kind::Level { from, to, rank_up, read_ms } => {
                    let lines = fanfare::level_lines(*from, *to, *rank_up, &handle);
                    let noise = self.noise.get_or_insert_with(noise).clone();
                    fanfare::view(t, *to, *rank_up, *read_ms, lines, noise, self.running(t, cx), screen, window)
                }
                Kind::Reveal { badge, quiet, left, cont, grand } => {
                    let of = reveal::Of { badge, quiet: *quiet, left: *left, cont: *cont, grand: *grand };
                    reveal::view(t, &of, self.running(t, cx), screen, window)
                }
            });
        }
        root.id("takeover")
            .occlude()
            .bg(gpui::transparent_black())
            .cursor(if tk.free { CursorStyle::PointingHand } else { CursorStyle::Arrow })
            .on_any_mouse_down(move |_, _, cx| {
                cx.stop_propagation();
                moments.update(cx, |m, cx| m.skip(cx));
            })
            .children(layers)
            .into_any_element()
    }
}

/// The hint at the foot, once a key or a click counts: it blinks from then on (`ms`).
pub fn hint(text: String, color: Hsla, ms: f32, screen: Size<Pixels>, r: &mut Running, window: &Window) -> Div {
    let unit = crate::u(1.0).to_pixels(window.rem_size()).as_f32();
    let size = (screen.width.as_f32() * 0.0095).clamp(11.0 * unit, 15.0 * unit);
    let look = || Look { family: orbiterm_ui::mono(), size, weight: FontWeight::BOLD, apart: 0.4, tall: 1.35, shades: vec![], blur: 0.0, fine: 1.0 };
    let words = r.shelf.words(("hint", 0), &[(upper(&text), color)], look, size, window);
    // It fades in first: the page's transition goes before its blinking.
    let on = if ms < 400.0 { ease(ms / 400.0) } else { ((ms / 550.0) as i64 % 2 == 0) as u8 as f32 };
    div().absolute().left((screen.width - words.size.width) / 2.0).bottom(screen.height * 0.07).opacity(on).child(words.view(Pose::default()))
}

/// Grain, for the takeover's ground: as an svg `fractalNoise` comes out, a light grey half there, both only a little uneven.
fn noise() -> Arc<RenderImage> {
    const SIDE: usize = 220;
    let mut dice = Dice::new(11);
    let grains: Vec<f32> = (0..SIDE * SIDE * 4).map(|_| 0.5 + (dice.roll() + dice.roll() + dice.roll() + dice.roll() - 2.0) * 0.21).collect();
    // Two pixels to a grain, one going over into the next, so that the tiles join without a seam.
    let mixed = |x: usize, y: usize, c: usize| {
        let at = |x: usize, y: usize| grains[(y / 2 % SIDE * SIDE + x / 2 % SIDE) * 4 + c];
        (at(x, y) + at(x + 1, y) + at(x, y + 1) + at(x + 1, y + 1)) / 4.0
    };
    // The filter works in linear light.
    let grey = |v: f32| ((1.055 * v.max(0.0).powf(1.0 / 2.4) - 0.055) * 255.0) as u8;
    let picture = image::RgbaImage::from_fn(SIDE as u32 * 2, SIDE as u32 * 2, |x, y| {
        let of = |c: usize| mixed(x as usize, y as usize, c);
        image::Rgba([grey(of(0)), grey(of(1)), grey(of(2)), (of(3).clamp(0.0, 1.0) * 255.0) as u8])
    });
    Arc::new(RenderImage::new(SmallVec::from_elem(image::Frame::new(picture), 1)))
}

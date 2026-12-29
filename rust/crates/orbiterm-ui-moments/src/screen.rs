//! What takes the whole screen: the level-up and rank-up takeover here, the badge reveal in `reveal.rs`, the flames along the
//! edges in `blaze.rs`. Sizes follow the screen as the page's `vw` and `vh` do; frames are asked for only while it is up.

use crate::blaze::{self, Blaze};
use crate::levelup::{DECRYPT_MS, Kind, LAND_MS, OUT_MS, Takeover};
use crate::model::Moments;
use crate::pointer::Pointer;
use crate::reveal::{self, Sparks};
use crate::{hex, rgb};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_cloud::xp;
use orbiterm_ui::shape::{spaced, upper};
use orbiterm_ui::{c, mono};
use orbiterm_ui_messages::data::{Tone, plain, rich};
use smallvec::SmallVec;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

const GLYPHS: &[u8] = b"!<>-_\\/[]{}=+*^?#$%&@01ABCDEFXZ";
/// The confetti starts here.
const CONFETTI_MS: f32 = 900.0;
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

/// A value on its way through places (part of the way, value), in between straight.
pub fn along(steps: &[(f32, f32)], p: f32) -> f32 {
    let after = steps.iter().position(|s| s.0 >= p).unwrap_or(steps.len() - 1);
    let (Some(&a), Some(&b)) = (steps.get(after.saturating_sub(1)), steps.get(after)) else { return 0.0 };
    if b.0 <= a.0 { b.1 } else { a.1 + (b.1 - a.1) * ((p - a.0) / (b.0 - a.0)).clamp(0.0, 1.0) }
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

/// A level-up's words: the breach log (the first line a warning), the title, the line under it and the last line.
pub struct Lines {
    pub log: Vec<String>,
    pub word: String,
    pub sub: Vec<(String, Tone)>,
    pub last: String,
}

impl Lines {
    /// How many letters there are to read; the log's dotted leaders are drawing, not reading.
    pub fn chars(&self) -> usize {
        let all = format!("{}{}{}{}", self.word, self.sub.iter().map(|s| s.0.as_str()).collect::<String>(), self.last, self.log.join("\n"));
        let mut n = 0;
        let mut rest = all.as_str();
        while let Some(at) = rest.find("..") {
            n += rest[..at].chars().count();
            rest = rest[at..].trim_start_matches('.');
        }
        n + rest.chars().count()
    }
}

pub fn level_lines(from: i64, to: i64, rank_up: bool, handle: &str) -> Lines {
    let (was, is) = (upper(&xp::rank(from).name()), upper(&xp::rank(to).name()));
    let name = if handle.is_empty() { t("messages.takeover.log.unknown") } else { handle.to_lowercase() };
    let article = if is.starts_with(['A', 'E', 'I', 'O', 'U']) { "AN" } else { "A" };
    let (from, level) = (from.to_string(), to.to_string());
    let change = if rank_up { tp("messages.takeover.log.rank", &[("from", &was), ("to", &is)]) } else { tp("messages.takeover.log.level", &[("from", &from), ("to", &level)]) };
    Lines {
        log: vec![t("messages.takeover.log.intrusion"), tp("messages.takeover.log.operator", &[("name", &name)]), t("messages.takeover.log.inject"), change, t("messages.takeover.log.access")],
        word: t(if rank_up { "messages.takeover.rankUp" } else { "messages.takeover.levelUp" }),
        sub: if rank_up { rich(&t("messages.takeover.now"), &[("article", article), ("rank", &is)]) } else { rich(&t("messages.takeover.level"), &[("level", &level)]) },
        last: if rank_up { plain(&t("messages.takeover.lv"), &[("level", &level)]) } else { is },
    }
}

/// A piece of the confetti.
struct Bit {
    at: (f32, f32),
    v: (f32, f32),
    size: (f32, f32),
    turn: f32,
    spin: f32,
    sway: f32,
    color: usize,
}

/// Confetti from the top of the screen, in the rank's colour and the app's, in four waves.
struct Confetti {
    bits: Vec<Bit>,
    dice: Dice,
    at: f32,
    wave: usize,
}

impl Confetti {
    fn new(seed: u64) -> Confetti {
        Confetti { bits: Vec::new(), dice: Dice::new(seed), at: 0.0, wave: 0 }
    }

    /// Moves on to `ms`.
    fn go(&mut self, ms: f32, w: f32, h: f32) {
        // When a wave comes, and one piece for this many points of width.
        const WAVES: [(f32, f32); 4] = [(0.0, 8.0), (600.0, 12.0), (1700.0, 16.0), (3000.0, 22.0)];
        while self.at < ms {
            let dt = ((ms - self.at) / STEP_MS).min(1.0);
            self.at += dt * STEP_MS + 0.001;
            while let Some((_, per)) = WAVES.get(self.wave).filter(|x| x.0 <= self.at) {
                self.wave += 1;
                for _ in 0..(w / per) as usize {
                    let d = &mut self.dice;
                    self.bits.push(Bit {
                        at: (d.roll() * w, -(10.0 + d.roll() * h * 0.3)),
                        v: ((d.roll() - 0.5) * 2.2, 2.0 + d.roll() * 3.0),
                        size: (5.0 + d.roll() * 6.0, 8.0 + d.roll() * 9.0),
                        turn: d.roll() * std::f32::consts::TAU,
                        spin: (d.roll() - 0.5) * 0.3,
                        sway: d.roll() * std::f32::consts::TAU,
                        color: (d.roll() * 7.0) as usize,
                    });
                }
            }
            for b in &mut self.bits {
                b.v.1 = (b.v.1 + 0.05 * dt).min(7.0);
                b.sway += 0.08 * dt;
                b.at.0 += (b.v.0 + b.sway.sin() * 0.9) * dt;
                b.at.1 += b.v.1 * dt;
                b.turn += b.spin * dt;
            }
            self.bits.retain(|b| b.at.1 < h + 20.0);
        }
    }

    fn paint(&self, origin: Point<Pixels>, colors: &[Hsla; 7], window: &mut Window) {
        for (i, color) in colors.iter().enumerate() {
            let pieces = self.bits.iter().filter(|b| b.color == i).map(|b| {
                let (sin, cos) = b.turn.sin_cos();
                let (w, h) = (b.size.0 / 2.0, (b.size.1 * (b.turn * 1.7).cos().abs()).max(1.0));
                let corner = |x: f32, y: f32| origin + point(px(b.at.0 + x * cos - y * sin), px(b.at.1 + x * sin + y * cos));
                let top = -b.size.1 / 2.0;
                [corner(-w, top), corner(w, top), corner(w, top + h), corner(-w, top + h)]
            });
            bars(window, *color, pieces);
        }
    }

    fn over(&self) -> bool {
        self.wave == 4 && self.bits.is_empty()
    }
}

/// What a takeover carries from frame to frame.
struct Running {
    seed: u64,
    confetti: Rc<RefCell<Confetti>>,
    sparks: Rc<RefCell<Sparks>>,
    band: Option<Arc<RenderImage>>,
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

    fn running(&mut self, tk: &Takeover, cx: &App) -> &Running {
        let i = self.running.iter().position(|r| r.seed == tk.seed).unwrap_or_else(|| {
            let band = match tk.kind {
                Kind::Level { to, rank_up: true, .. } => headband(to, cx),
                _ => None,
            };
            self.running.push(Running { seed: tk.seed, confetti: Rc::new(RefCell::new(Confetti::new(tk.seed))), sparks: Rc::new(RefCell::new(Sparks::new(tk.seed))), band });
            self.running.len() - 1
        });
        &self.running[i]
    }
}

impl Render for Screen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.blaze.look(window);
        let p = &self.moments.read(cx).progress;
        let (takeover, leaving, flames) = (p.takeover.clone(), p.leaving.clone(), p.flames);
        let handle = self.moments.read(cx).world.me.handle.clone();
        let calm = cx.reduce_motion();
        if flames.is_some() {
            blaze::keep(|s: &mut Self| &mut s.blaze, |s, cx| s.moments.read(cx).progress.flames, self, calm, cx);
        }
        let strips = self.blaze.strips.clone();
        let root = div().size_full().relative().overflow_hidden();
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
                    let lines = level_lines(*from, *to, *rank_up, &handle);
                    if self.noise.is_none() {
                        self.noise = Some(noise());
                    }
                    let noise = self.noise.clone();
                    let r = self.running(t, cx);
                    level(t, *to, *read_ms, lines, r.confetti.clone(), r.band.clone(), noise, calm, screen)
                }
                Kind::Reveal { badge, quiet, left, cont, grand } => reveal::view(t, badge, *quiet, *left, *cont, *grand, self.running(t, cx).sparks.clone(), calm, screen),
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

/// The hint at the foot, once a key or a click counts: it blinks.
pub fn hint(text: String, color: Hsla, ms: f32, h: f32, w: f32) -> Div {
    let size = px((w * 0.0095).clamp(11.0, 15.0));
    let on = (ms / 550.0) as i64 % 2 == 0;
    div().absolute().left_0().right_0().bottom(px(h * 0.07)).flex().justify_center().font_weight(FontWeight::BOLD).text_size(size).text_color(color).opacity(if on { 1.0 } else { 0.0 }).child(spaced(&upper(&text), 0.4, size))
}

/// Grain, for the takeover's ground.
fn noise() -> Arc<RenderImage> {
    let mut dice = Dice::new(11);
    let pixels = (0..220 * 220).flat_map(|_| [dice.roll(), dice.roll(), dice.roll(), dice.roll()].map(|v| (v * 255.0) as u8)).collect();
    let image = image::RgbaImage::from_raw(220, 220, pixels).expect("220 squared");
    Arc::new(RenderImage::new(SmallVec::from_elem(image::Frame::new(image), 1)))
}

/// The ninja's headband in the rank's colour, the app's logo engraved on its plate (xp.js `headband`).
fn headband(level: i64, cx: &App) -> Option<Arc<RenderImage>> {
    const LOGO: &[u8] = include_bytes!("../../../../mac/Resources/web/logo.png");
    let (r, g, b) = xp::rank(level).color;
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="640" height="256" viewBox="0 0 160 64"><g fill="rgb({r},{g},{b})"><path opacity=".7" d="M146 26c8 4 12 12 11 24h-6c0-10-3-16-9-19z"/><path opacity=".7" d="M144 31c6 7 7 16 4 27l-6-2c3-9 2-16-3-21z"/><path d="M4 22Q80 14 156 22v20Q80 34 4 42z"/></g><path fill="#000" fill-opacity=".24" d="M4 34Q80 26 156 34v8Q80 34 4 42z"/><path fill="none" stroke="#fff" stroke-opacity=".3" stroke-width=".8" stroke-dasharray="3 2.5" d="M6 25.5Q80 17.5 154 25.5M6 39Q80 31 154 39"/><rect x="36" y="10" width="88" height="42" rx="5" fill="#aeb8c3" stroke="#4b545e" stroke-width="1.5"/><rect x="38" y="12" width="84" height="17" rx="4" fill="#fff" fill-opacity=".45"/><rect x="38" y="36" width="84" height="14" rx="4" fill="#000" fill-opacity=".14"/><path d="M60 12h15L55 50H40z" fill="#fff" fill-opacity=".14"/><rect x="39.5" y="13.5" width="81" height="35" rx="3.5" fill="none" stroke="#fff" stroke-opacity=".5" stroke-width=".8"/><g fill="#6c7681"><circle cx="42" cy="16" r="1.8"/><circle cx="118" cy="16" r="1.8"/><circle cx="42" cy="46" r="1.8"/><circle cx="118" cy="46" r="1.8"/></g></svg>"##
    );
    let drawn = Image::from_bytes(ImageFormat::Svg, svg.into_bytes()).to_image_data(cx.svg_renderer()).ok()?;
    let whole = drawn.size(0);
    let (w, h) = (whole.width.0 as u32, whole.height.0 as u32);
    let mut plate = image::RgbaImage::from_raw(w, h, drawn.as_bytes(0)?.to_vec())?;
    // The logo's shape cut into the metal: dark, over a light edge a little lower.
    let s = w as f32 / 160.0;
    let mark = image::load_from_memory(LOGO).ok()?.resize((38.0 * s) as u32, (30.0 * s) as u32, image::imageops::FilterType::Triangle).into_rgba8();
    let (x, y) = (61.0 * s + (38.0 * s - mark.width() as f32) / 2.0, 16.0 * s + (30.0 * s - mark.height() as f32) / 2.0);
    for (dx, dy, color, strength) in [(0.8 * s, 0.9 * s, [255.0; 3], 0.7), (0.0, 0.0, [74.0, 64.0, 56.0], 1.0)] {
        for (px, py, p) in mark.enumerate_pixels() {
            let (px, py) = ((x + dx) as u32 + px, (y + dy) as u32 + py);
            if let Some(on) = plate.get_pixel_mut_checked(px, py) {
                let a = p[3] as f32 / 255.0 * strength;
                for i in 0..3 {
                    on[i] = (on[i] as f32 * (1.0 - a) + color[i] * a) as u8;
                }
            }
        }
    }
    Some(Arc::new(RenderImage::new(SmallVec::from_elem(image::Frame::new(plate), 1))))
}

// ---------- the level-up ----------

fn level(tk: &Takeover, to: i64, read_ms: u64, l: Lines, confetti: Rc<RefCell<Confetti>>, band: Option<Arc<RenderImage>>, noise: Option<Arc<RenderImage>>, calm: bool, screen: Size<Pixels>) -> AnyElement {
    let ms = tk.t0.elapsed().as_secs_f32() * 1000.0;
    let (w, h) = (screen.width.as_f32(), screen.height.as_f32());
    let seed = tk.seed;
    let (r, g, b) = xp::rank(to).color;
    let rank = rgb(r, g, b);
    let land = LAND_MS as f32;
    let since = ms - land;
    let landed = since >= 0.0;
    let half = read_ms as f32 / 2.0;
    let out = tk.out.map(|o| (o.elapsed().as_millis() as f32 / OUT_MS as f32).min(1.0));
    // The picture breaks up until the title lands, and once more halfway through.
    let glitch = !calm && (!landed || (half..half + 130.0).contains(&since));

    // The log, a line at a time, a block at its end.
    let small = px((w * 0.01).clamp(11.0, 16.0));
    let typed = (((ms - 90.0) / 120.0).floor() + 1.0).max(0.0) as usize;
    let mut log = div().absolute().left(px(w * 0.03)).right(px(w * 0.03)).top(px(h * 0.04)).flex().flex_col().text_size(small).line_height(relative(1.65)).font_weight(FontWeight::BOLD);
    for (i, line) in l.log.iter().take(typed).enumerate() {
        let caret = i + 1 == typed.min(l.log.len()) && (ms / 250.0) as i64 % 2 == 0;
        log = log.child(
            div().flex().items_center().text_color(if i == 0 { c("red") } else { rank }).child(line.clone()).children(caret.then(|| div().ml(small * 0.2).w(small * 0.6).h(small * 1.05).bg(rank))),
        );
    }

    // The title: its letters settle from random ones, then it lands.
    let letters: Vec<char> = l.word.chars().collect();
    let settled = (((ms - DECRYPT_MS as f32) / (land - DECRYPT_MS as f32)).clamp(0.0, 1.0) * letters.len() as f32) as usize;
    let turn = (ms / 40.0) as u64;
    let title: String = if ms < 260.0 {
        String::new()
    } else {
        letters.iter().enumerate().map(|(i, ch)| if i < settled || *ch == ' ' { *ch } else { GLYPHS[(rnd(seed, i as u64, turn) * GLYPHS.len() as f32) as usize % GLYPHS.len()] as char }).collect()
    };
    let grow = if calm || !(0.0..260.0).contains(&since) { 1.0 } else { [1.25, 1.1, 0.98][(since / 87.0) as usize % 3] };
    let full = (w * 0.15).min(h * 0.24).min(w * 1.2 / letters.len().max(1) as f32);
    let big = px(full * grow);
    let words = |color: Hsla| spaced(&title, 0.04, big).text_size(big).line_height(big).text_color(color);
    // A slice of it in another colour, a little aside.
    let slice = |color: Hsla, aside: f32, from: f32, upto: f32| {
        div().absolute().left(big * aside).top(big * from).h(big * (upto - from)).overflow_hidden().opacity(if landed { 0.55 } else { 1.0 }).child(words(color).relative().top(-big * from))
    };
    let (up, low) = ([(0.0, 0.15), (0.3, 0.58), (0.72, 0.96), (0.08, 0.38), (0.46, 0.72)], [(0.6, 0.88), (0.14, 0.3), (0.82, 0.98), (0.36, 0.6)]);
    let a = up[if calm { 0 } else { (ms / 140.0) as usize % 5 }];
    let b = low[if calm { 0 } else { (ms / 137.5) as usize % 4 }];
    // text-shadow: 0 0 .1em and 0 0 .45em in the rank's colour, as rings of copies of the letters.
    let halo: Vec<(f32, f32, f32)> = [(0.03, 0.2), (0.07, 0.12), (0.12, 0.07)].iter().flat_map(|&(r, a)| (0..8).map(move |i| { let t = i as f32 / 8.0 * std::f32::consts::TAU; (r * t.cos(), r * t.sin(), a) })).collect();
    let title = div()
        .relative()
        .h(px(full))
        .flex()
        .items_center()
        .font_weight(FontWeight::EXTRA_BOLD)
        .opacity(if landed { (0.4 + since / 350.0).min(1.0) } else { 1.0 })
        .child(canvas(|_, _, _| {}, move |b, _, window, _| {
            // The letters' own light: soft bars behind them.
            let bar = Bounds::new(point(b.left(), b.top() + b.size.height * 0.28), size(b.size.width, b.size.height * 0.44));
            window.paint_drop_shadows(bar, Corners::all(bar.size.height / 2.0), &[glow(rank.opacity(0.34), px(full * 0.56))]);
        }).absolute().inset_0())
        // The slices blend "screen" in the page, so they never show over the white letters: they lie under them.
        .child(div().relative().children(halo.iter().map(|&(dx, dy, a)| div().absolute().left(big * dx).top(big * dy).child(words(rank.opacity(a))))).child(slice(c("amber").opacity(0.85), -0.035, a.0, a.1)).child(slice(c("red").opacity(0.85), 0.035, b.0, b.1)).child(words(white()).relative()));

    // The lines under it rise one after the other.
    let rise = |at: f32| ((since - at) / 400.0).clamp(0.0, 1.0);
    let (s2, s3) = (px((w * 0.03).min(h * 0.044)), px((w * 0.014).min(h * 0.022)));
    let sub = div().flex().flex_wrap().justify_center().max_w(px(w * 0.92)).font_weight(FontWeight::EXTRA_BOLD).text_size(s2).mt(px(h * (0.02 + 0.012 * (1.0 - rise(160.0))))).opacity(rise(160.0)).children(
        l.sub.iter().map(|(text, tone)| spaced(text, 0.3, s2).pr(s2 * 0.3).text_color(if *tone == Tone::Bold { rank } else { c("hi") })),
    );
    let last = div().font_weight(FontWeight::BOLD).text_size(s3).text_color(rank.opacity(0.9)).mt(px(h * (0.012 + 0.012 * (1.0 - rise(300.0))))).opacity(rise(300.0)).child(spaced(&l.last, 0.5, s3));
    let band = band.map(|image| {
        // It drops onto the title and settles.
        let p = if calm { 1.0 } else { (since / 700.0).clamp(0.0, 1.0) };
        let e = 1.0 - (1.0 - p).powi(3) * (1.0 - 2.2 * p);
        let wide = (w * 0.24).min(340.0);
        div().w(px(wide)).h(px(wide * 0.4)).mb(px(h * 0.025)).relative().top(px(-h * 0.07 * (1.0 - e))).opacity(if landed { (p * 3.0).min(1.0) } else { 0.0 }).child(img(image).size_full())
    });
    let (dx, dy) = if glitch { [(0.0, 0.0), (-0.016, 0.004), (0.011, -0.003), (-0.005, 0.0)][(ms / 60.0) as usize % 4] } else { (0.0, 0.0) };
    let center = div().absolute().top(px(h * dy)).left(px(w * dx)).w(px(w)).h(px(h)).flex().flex_col().items_center().justify_center().children(band).child(title).child(sub).child(last);

    let deep = c("deep");
    let colors = [rank, rank, c("accent"), c("accent-soft"), c("amber"), white(), c("red")];
    let veil = if calm { (ms / 200.0).min(1.0) } else { along(&[(0.0, 0.0), (0.2, 0.9), (0.4, 0.25), (0.6, 1.0), (0.8, 0.55), (1.0, 1.0)], ms / 500.0) };
    let breaking = !calm && (glitch || out.is_some());
    let ground = canvas(|_, _, _| {}, move |b, _, window, _| {
        window.paint_quad(fill(b, deep.opacity(0.84 * veil)));
        let mid = point(b.center().x, b.top() + b.size.height * 0.46);
        let (rw, rh) = (b.size.width * 0.18, b.size.height * 0.14);
        window.paint_drop_shadows(Bounds::new(point(mid.x - rw, mid.y - rh), size(rw * 2.0, rh * 2.0)), Corners::all(rh), &[glow(rank.opacity(0.2 * veil), b.size.height * 0.48)]);
    });
    let grain = noise.filter(|_| !calm).map(|noise| {
        let drawn = canvas(|_, _, _| {}, move |b, _, window, _| {
            let step = (ms / 75.0) as u64;
            let mut y = -rnd(1, step, 2) * 220.0;
            while y < b.size.height.as_f32() {
                let mut x = -rnd(1, step, 1) * 220.0;
                while x < b.size.width.as_f32() {
                    let tile = Bounds::new(b.origin + point(px(x), px(y)), size(px(220.0), px(220.0)));
                    let _ = window.paint_image(tile, tile, Corners::default(), noise.clone(), 0, false);
                    x += 220.0;
                }
                y += 220.0;
            }
        });
        div().absolute().inset_0().opacity(if glitch { 0.3 } else { 0.08 }).child(drawn.size_full())
    });
    let pieces = canvas(|_, _, _| {}, move |b, _, window, _| {
        if !calm && ms >= CONFETTI_MS {
            let mut confetti = confetti.borrow_mut();
            confetti.go(ms - CONFETTI_MS, b.size.width.as_f32(), b.size.height.as_f32());
            if !confetti.over() {
                confetti.paint(b.origin, &colors, window);
            }
        }
        if breaking {
            let sway = ((ms / 53.0) as i64 % 6 - 3).abs() as f32 / 3.0 * 0.08 - 0.04;
            for i in 0..14u64 {
                let color = if rnd(seed, i, 1) < 0.4 { rank } else { [hex(0xf88008), hex(0xffb057), hex(0xffd23f), hex(0xff4d4d), white()][(rnd(seed, i, 2) * 5.0) as usize % 5] };
                let place = point(b.left() + b.size.width * (rnd(seed, i, 3) * 0.7 - 0.1 + sway), b.top() + b.size.height * rnd(seed, i, 4));
                window.paint_quad(fill(Bounds::new(place, size(b.size.width * (0.3 + 0.8 * rnd(seed, i, 5)), b.size.height * (0.003 + 0.05 * rnd(seed, i, 6)))), color.opacity(0.42)));
            }
        }
    });
    let scan = canvas(|_, _, _| {}, |b, _, window, _| {
        let mut y = b.top();
        while y < b.bottom() {
            window.paint_quad(fill(Bounds::new(point(b.left(), y), size(b.size.width, px(1.0))), black().opacity(0.3)));
            y += px(3.0);
        }
    });
    let (shown, aside) = out.map_or((1.0, 0.0), |p| if calm { (1.0 - p, 0.0) } else { (along(&[(0.0, 1.0), (0.25, 0.6), (0.5, 0.85), (0.75, 0.3), (1.0, 0.0)], p), along(&[(0.0, 0.0), (0.25, -0.02), (0.5, 0.012), (0.75, 0.0), (1.0, 0.0)], p)) });
    div()
        .absolute()
        .top_0()
        .left(px(w * aside))
        .w(px(w))
        .h(px(h))
        .opacity(shown)
        .font_family(mono())
        .text_color(c("hi"))
        .child(ground.absolute().inset_0().size_full())
        .children(grain)
        .child(pieces.absolute().inset_0().size_full())
        .child(log)
        .child(center)
        .when(tk.free, |d| d.child(hint(t("messages.takeover.hint"), rank.opacity(0.85), ms, h, w)))
        .child(scan.absolute().inset_0().size_full())
        .into_any_element()
}

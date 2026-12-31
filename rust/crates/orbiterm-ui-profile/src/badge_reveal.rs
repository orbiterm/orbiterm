//! A badge as its reveal shows it (messages.css `.rv-art`): its black shape with its colour glowing round it until the burst,
//! then itself, white-hot and settling, with its own light and shadow behind it and a gleam crossing its face.

use crate::badge_art::{art, ask, clean_id, grand, known, medal_words, metal, name_of, revealed, tier_of};
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::em;
use orbiterm_ui::hand;
use orbiterm_ui::pictures::soften;
use orbiterm_ui_moments::words::{Pose, lay};
use orbiterm_ui_moments::Showing;
use std::cell::{OnceCell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

type Colour = (u8, u8, u8);

/// How much brighter the slam starts, and a step on its way down.
const HEAT: f32 = 2.6;
const WARMTH: f32 = 1.7;
/// How soft the slam's wide glow starts and ends, in hundredths of the screen's height.
const FAR: f32 = 4.0;
const NEAR: f32 = 1.4;
/// How many steps of light the gleam's stripe has from its edge to its middle.
const STEPS: usize = 20;

/// A picture made of the badge's own, and the part of the badge's square it fills: where it begins and its size, in sides.
#[derive(Clone)]
pub(crate) struct Made(Arc<RenderImage>, Point<f32>, Size<f32>);

/// The pictures made of a badge's own, each when it is first asked for.
#[derive(Clone, Copy)]
enum Layer {
    /// Its shape in black, and what glows round that until the burst.
    Shape,
    Shade,
    /// Its shape in its colour, for a thin line round it.
    Rim,
    /// Its light and its shadow (`.badge-art`'s two drop-shadows), the same at the slam's heat, and the slam's own glow, wide
    /// and drawn in.
    Aura,
    HotAura,
    Flare,
    Close,
    /// Itself white-hot, on its way from that, and as the gleam shows it.
    Hot,
    Warm,
    Gleam,
}

struct Lit {
    from: Arc<RenderImage>,
    glow: (Colour, Colour),
    /// A hundredth of the screen's height in the picture's pixels: what the shadows are measured in.
    vh: f32,
    made: [OnceCell<Option<Made>>; 10],
}

thread_local!(static LIT: RefCell<Vec<Rc<Lit>>> = const { RefCell::new(Vec::new()) });

/// Two at a time: one badge fades away while the next one's reveal has begun.
fn lit(from: &Arc<RenderImage>, glow: (Colour, Colour), vh: f32) -> Rc<Lit> {
    LIT.with_borrow_mut(|all| {
        if let Some(lit) = all.iter().find(|l| Arc::ptr_eq(&l.from, from) && l.vh == vh) {
            return lit.clone();
        }
        let lit = Rc::new(Lit { from: from.clone(), glow, vh, made: Default::default() });
        all.insert(0, lit.clone());
        all.truncate(2);
        lit
    })
}

impl Lit {
    fn get(&self, layer: Layer) -> Option<Made> {
        self.made[layer as usize].get_or_init(|| self.make(layer)).clone()
    }

    /// Makes one more of the pictures the burst will need.
    fn warm(&self) {
        let next = [Layer::Aura, Layer::Hot, Layer::HotAura, Layer::Flare, Layer::Close, Layer::Warm, Layer::Gleam].into_iter().find(|l| self.made[*l as usize].get().is_none());
        if let Some(next) = next {
            self.get(next);
        }
    }

    fn make(&self, layer: Layer) -> Option<Made> {
        let whole = |picture: Option<Arc<RenderImage>>| picture.map(|p| Made(p, Point::default(), size(1.0, 1.0)));
        let ((r, g, b), soft) = self.glow;
        let hot = [r, g, b].map(|v| (v as f32 * HEAT).min(255.0) as u8);
        match layer {
            Layer::Shape => whole(bake(&self.from, 0.0, 1.0)),
            Layer::Rim => whole(tinted(&self.from, (r, g, b))),
            Layer::Hot => whole(bake(&self.from, HEAT, 1.0)),
            Layer::Warm => whole(bake(&self.from, WARMTH, 1.0)),
            Layer::Gleam => whole(bake(&self.from, 2.4, 0.4)),
            Layer::Aura => self.halo((r, g, b), |f| f.aura()),
            Layer::HotAura => self.halo((hot[0], hot[1], hot[2]), |f| f.aura()),
            Layer::Shade => self.halo((r, g, b), |f| f.shade()),
            Layer::Flare => self.halo(soft, |f| f.flare(FAR)),
            Layer::Close => self.halo(soft, |f| f.flare(NEAR)),
        }
    }

    /// Soft light round the badge's shape in one colour: how much of a pixel is that colour, how much is there at all (what
    /// remains is black).
    fn halo(&self, rgb: Colour, of: impl Fn(&Field) -> (Vec<f32>, Vec<f32>)) -> Option<Made> {
        // Shadows no finer than 1.4 of that unit, and none that reach farther than 14.
        let f = Field::new(&self.from, self.vh, 1.4, 14.0)?;
        let (colour, all) = of(&f);
        let pixels = colour.iter().zip(&all).flat_map(|(c, a)| {
            let k = c / a.max(0.0001);
            [rgb.2 as f32 * k, rgb.1 as f32 * k, rgb.0 as f32 * k, a * 255.0].map(|v| v.round().clamp(0.0, 255.0) as u8)
        });
        f.picture(&self.from, pixels.collect())
    }
}

/// The shape of a picture in one colour.
fn tinted(from: &RenderImage, (r, g, b): Colour) -> Option<Arc<RenderImage>> {
    let size = from.size(0);
    let mut pixels = image::RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, from.as_bytes(0)?.to_vec())?;
    for p in pixels.chunks_exact_mut(4) {
        [p[0], p[1], p[2]] = [b, g, r];
    }
    Some(Arc::new(RenderImage::new(smallvec::SmallVec::from_elem(image::Frame::new(pixels), 1))))
}

/// brightness(`mul`), then saturate(`sat`).
pub(crate) fn bake(from: &RenderImage, mul: f32, sat: f32) -> Option<Arc<RenderImage>> {
    let size = from.size(0);
    let mut pixels = image::RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, from.as_bytes(0)?.to_vec())?;
    for p in pixels.chunks_exact_mut(4) {
        // Blue, green, red, alpha.
        let lit = [p[0], p[1], p[2]].map(|c| (c as f32 * mul).min(255.0));
        let luma = 0.2126 * lit[2] + 0.7152 * lit[1] + 0.0722 * lit[0];
        for i in 0..3 {
            p[i] = (luma + sat * (lit[i] - luma)).clamp(0.0, 255.0).round() as u8;
        }
    }
    Some(Arc::new(RenderImage::new(smallvec::SmallVec::from_elem(image::Frame::new(pixels), 1))))
}

/// The badge's shape on a ground wide enough for its glow, with only as many pixels as something so soft needs.
pub(crate) struct Field {
    pub shape: Vec<f32>,
    size: (usize, usize),
    /// This many pixels of the picture are one here; the ground's margin is `edge` of these.
    one: usize,
    edge: usize,
    /// What its shadows are measured in: a hundredth of the screen's height, or a css pixel.
    unit: f32,
}

impl Field {
    /// `unit` in the picture's pixels; its softest and its farthest shadow in that unit.
    pub fn new(from: &RenderImage, unit: f32, finest: f32, reach: f32) -> Option<Field> {
        let size = from.size(0);
        let (w, h, src) = (size.width.0 as usize, size.height.0 as usize, from.as_bytes(0)?);
        let one = (finest * unit / 2.5).floor().clamp(1.0, 32.0) as usize;
        let edge = (reach * unit / one as f32).ceil() as usize;
        let size = (w.div_ceil(one) + 2 * edge, h.div_ceil(one) + 2 * edge);
        let mut shape = vec![0f32; size.0 * size.1];
        for (i, p) in src.chunks_exact(4).enumerate() {
            shape[(i / w / one + edge) * size.0 + i % w / one + edge] += p[3] as f32 / 255.0 / (one * one) as f32;
        }
        Some(Field { shape, size, one, edge, unit: unit / one as f32 })
    }

    /// `pixels` of this ground, and where they lie on the badge.
    pub fn picture(&self, from: &RenderImage, pixels: Vec<u8>) -> Option<Made> {
        let picture = image::RgbaImage::from_raw(self.size.0 as u32, self.size.1 as u32, pixels)?;
        let from = from.size(0);
        let (w, h) = (from.width.0 as f32, from.height.0 as f32);
        let edge = (self.edge * self.one) as f32;
        let part = size((self.size.0 * self.one) as f32 / w, (self.size.1 * self.one) as f32 / h);
        Some(Made(Arc::new(RenderImage::new(smallvec::SmallVec::from_elem(image::Frame::new(picture), 1))), point(-edge / w, -edge / h), part))
    }

    /// css `drop-shadow(0 down blur)` of this shape.
    pub fn shadow(&self, of: &[f32], down: f32, blur: f32, strength: f32) -> Vec<f32> {
        let (w, down) = (self.size.0, down * self.unit);
        let (rows, part) = (down.floor() as usize, down.fract());
        let above = |i: usize, rows: usize| i.checked_sub(rows * w).map_or(0.0, |i| of[i]);
        let mut a: Vec<f32> = (0..of.len()).map(|i| (above(i, rows) * (1.0 - part) + above(i, rows + 1) * part) * strength).collect();
        soften(&mut a, w, self.size.1, blur * self.unit);
        a
    }

    /// The shape with its light, and that with its black shadow: how strong each of the two is on its own ground.
    fn worn(&self) -> (Vec<f32>, Vec<f32>) {
        let light = self.shadow(&self.shape, 0.0, 2.2, 0.75);
        let black = self.shadow(&over(&self.shape, &light), 1.5, 2.0, 0.6);
        (light, black)
    }

    fn aura(&self) -> (Vec<f32>, Vec<f32>) {
        let (light, black) = self.worn();
        let all = over(&light, &black);
        (light, all)
    }

    fn shade(&self) -> (Vec<f32>, Vec<f32>) {
        let (light, black) = self.worn();
        let dark = over(&light, &black);
        let glow = self.shadow(&over(&self.shape, &dark), 0.0, 1.4, 0.85);
        (glow.iter().zip(&dark).map(|(g, d)| g * (1.0 - d)).collect(), over(&dark, &glow))
    }

    fn flare(&self, soft: f32) -> (Vec<f32>, Vec<f32>) {
        let (light, black) = self.worn();
        let glow = self.shadow(&over(&self.shape, &over(&light, &black)), 0.0, soft, 1.0);
        (glow.clone(), glow)
    }
}

/// One strength over another.
pub(crate) fn over(top: &[f32], under: &[f32]) -> Vec<f32> {
    top.iter().zip(under).map(|(t, u)| t + u * (1.0 - t)).collect()
}

/// A made picture where `pose` puts it, on the badge's square.
pub(crate) fn layer(made: Option<Made>, pose: Pose, strength: f32, soft: bool) -> Option<Div> {
    let Made(picture, from, part) = made.filter(|_| strength > 0.003)?;
    let drawn = canvas(|_, _, _| {}, move |b, _, window, _| {
        let rest = Bounds::new(b.origin + point(b.size.width * from.x, b.size.height * from.y), size(b.size.width * part.width, b.size.height * part.height));
        lay(window, &picture, rest, b.center(), &pose, None, soft);
    });
    Some(div().absolute().inset_0().opacity(strength.min(1.0)).child(drawn.size_full()))
}

/// The gleam (badge-art.js `gleam`): the brightened copy through a stripe that has crossed `k` of the way.
fn gleam(bright: Arc<RenderImage>, k: f32, pose: Pose) -> impl Iterator<Item = Div> {
    (0..STEPS).map(move |step| {
        let bright = bright.clone();
        // The steps lie over each other: each adds what is missing to its own strength (0.85 in the stripe's middle).
        let strength = |step: usize| 0.85 * (step as f32 + 0.5) / STEPS as f32;
        let below = if step == 0 { 0.0 } else { strength(step - 1) };
        let stripe = canvas(|_, _, _| {}, move |b, _, window, _| {
            let b = pose.placed(b, b.center());
            // The stripe leans 20 degrees: rows thin enough that the stairs of a step this faint can't be seen.
            let (w, h) = (b.size.width.as_f32(), b.size.height.as_f32());
            let rows = (h / 3.0).ceil().clamp(1.0, 200.0) as usize;
            let (mid, half) = (w * (-0.5 + 2.0 * k), 0.24 * w + 0.0291 * h);
            let reach = half * (1.0 - step as f32 / STEPS as f32);
            for row in 0..rows {
                let (y0, y1) = (h * row as f32 / rows as f32, h * (row + 1) as f32 / rows as f32);
                let x = mid - 0.364 * ((y0 + y1) / 2.0 - h / 2.0);
                let slice = Bounds::from_corners(b.origin + point(px(x - reach), px(y0)), b.origin + point(px(x + reach), px(y1))).intersect(&b);
                if slice.size.width > px(0.0) {
                    let _ = window.paint_image(slice, b, Corners::default(), bright.clone(), 0, false);
                }
            }
        });
        div().absolute().inset_0().opacity((strength(step) - below) / (1.0 - below)).child(stripe.size_full())
    })
}

/// The gleam `k` (0..1) of its way over a badge that stands still.
pub(crate) fn shine(picture: &Arc<RenderImage>, k: f32) -> Vec<Div> {
    let bright = lit(picture, ((0, 0, 0), (0, 0, 0)), 1.0).get(Layer::Gleam);
    bright.map_or_else(Vec::new, |b| gleam(b.0, k, Pose::default()).collect())
}

#[derive(IntoElement)]
struct Shown {
    id: String,
    tier: i64,
    glow: (Colour, Colour),
    now: Showing,
}

impl Shown {
    /// What stands on a medal we draw ourselves.
    fn words(&self, here: bool, now: &Showing, window: &Window) -> Option<Div> {
        let shown = now.side * now.pose.scale;
        let words = here.then(|| medal_words(&self.id, self.tier, shown / em(1.0).to_pixels(window.rem_size()))).flatten()?;
        Some(div().absolute().left((now.side - shown) / 2.0 + now.pose.shift.x).top((now.side - shown) / 2.0 + now.pose.shift.y).size(shown).child(words))
    }
}

impl RenderOnce for Shown {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let now = self.now;
        let frame = div().size(now.side);
        // `here`: drawn by us, a picture of the catalog isn't there (yet).
        let (picture, here) = art(&self.id, self.tier, now.side.as_f32().ceil() as u32, false, cx);
        let Some(picture) = picture else { return frame };
        let lit = lit(&picture, self.glow, (now.vh / now.side * picture.size(0).width.0 as f32 * 8.0).round() / 8.0);
        let part = |which: Layer, strength: f32, soft: bool| if strength > 0.0 { layer(lit.get(which), now.pose, strength, soft) } else { None };
        if hand::own() {
            // Its black shape with a thin line of its colour round it, then only itself.
            if now.dark {
                let rim = [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)].map(|(x, y)| Pose { shift: now.pose.shift + point(px(x), px(y)), ..now.pose });
                return frame.children(rim.into_iter().filter_map(|pose| layer(lit.get(Layer::Rim), pose, 1.0, false))).children(part(Layer::Shape, 1.0, false));
            }
            return frame.children(layer(Some(Made(picture, Point::default(), size(1.0, 1.0))), now.pose, 1.0, false)).children(self.words(here, &now, window));
        }
        if now.dark {
            lit.warm();
            return frame.children(part(Layer::Shade, 1.0, true)).children(part(Layer::Shape, 1.0, false));
        }
        let heat = ((now.bright - 1.0) / (HEAT - 1.0)).clamp(0.0, 1.0);
        let (warm, hot) = (((now.bright - 1.0) / (WARMTH - 1.0)).clamp(0.0, 1.0), ((now.bright - WARMTH) / (HEAT - WARMTH)).clamp(0.0, 1.0));
        // Its glow draws in as it fades.
        let wide = ((now.flare * FAR - NEAR) / (FAR - NEAR)).clamp(0.0, 1.0);
        let placed = self.words(here, &now, window);
        frame
            .children(part(Layer::Flare, now.flare * wide, true))
            .children(part(Layer::Close, now.flare * (1.0 - wide), true))
            .children(part(Layer::Aura, 1.0, true))
            .children(part(Layer::HotAura, heat, true))
            .children(layer(Some(Made(picture, Point::default(), size(1.0, 1.0))), now.pose, 1.0, false))
            .children(placed)
            .children(part(Layer::Warm, warm, false))
            .children(part(Layer::Hot, hot, false))
            // Only a picture of the catalog gleams (nothing for a drawn one).
            .when_some(now.gleam.filter(|_| !here).and_then(|k| Some((k, lit.get(Layer::Gleam)?))), |d, (k, bright)| d.children(gleam(bright.0, k, now.pose)))
    }
}

/// This art for `orbiterm_ui_moments`.
struct Moments;

impl orbiterm_ui_moments::Badges for Moments {
    fn name(&self, id: &str) -> String {
        name_of(id, "")
    }

    fn tier_name(&self, id: &str, tier: i64, tiers: i64) -> String {
        tier_of(id, tier, Some(tiers > 1))
    }

    fn grand(&self, id: &str, tier: i64) -> bool {
        grand(id, tier)
    }

    fn glow(&self, id: &str, tier: i64) -> (Colour, Colour) {
        let m = metal(&clean_id(id), tier);
        let of = |hex: &str| {
            orbiterm_base::color::Rgb::parse(hex).map_or((201, 138, 85), |c| {
                let v = c.to_u32();
                ((v >> 16) as u8, (v >> 8) as u8, v as u8)
            })
        };
        (of(&m[1]), of(&m[2]))
    }

    fn known(&self, id: &str) -> bool {
        known(id)
    }

    fn ask(&self, came: &[(String, i64)], cx: &mut App) -> Option<Task<()>> {
        came.iter().any(|(id, tier)| !known(id) || !revealed(id, *tier)).then(|| ask(cx))
    }

    fn show(&self, id: &str, tier: i64, now: Showing) -> AnyElement {
        Shown { id: id.to_owned(), tier, glow: self.glow(id, tier), now }.into_any_element()
    }

    fn rest(&self) {
        LIT.with_borrow_mut(Vec::clear);
    }
}

/// Gives the badge moments this art.
pub fn hook() {
    orbiterm_ui_moments::set_hooks(Arc::new(Moments));
}

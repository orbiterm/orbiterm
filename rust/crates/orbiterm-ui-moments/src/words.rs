//! Pictures that stand as css transforms put them: a title's words with their shadows, a badge, a band. The text system draws
//! words upright and in whole sizes, so here a line of them is a picture: it can grow, lean, be cut in slices and come out of a
//! blur, as the pages do it with theirs.

use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::ease::frames;
use orbiterm_ui::hand;
use orbiterm_ui::pictures::{soften, stain};
use smallvec::SmallVec;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// css `text-shadow: 0 down blur color`, in points.
#[derive(Clone, Copy, PartialEq)]
pub struct Shade {
    pub down: f32,
    pub blur: f32,
    pub color: Hsla,
}

impl Shade {
    pub fn new(blur: f32, color: Hsla) -> Shade {
        Shade { down: 0.0, blur, color }
    }

    /// css `filter: drop-shadow(0 0 soft color)`: a filter's number is the sigma, and is drawn as asked.
    pub fn filter(soft: f32, color: Hsla) -> Shade {
        Shade::new(if cfg!(target_os = "macos") { soft / 0.42 } else { soft * 2.0 }, color)
    }
}

/// How a line of words looks: its size in points, the space after each letter and the line's height in its own size, its
/// shadows (the first on top, as css has them).
pub struct Look {
    pub family: SharedString,
    pub size: f32,
    pub weight: FontWeight,
    pub apart: f32,
    pub tall: f32,
    pub shades: Vec<Shade>,
    /// css `filter: blur()` it comes out of.
    pub blur: f32,
    /// How fine its picture is, as a part of the screen's own points.
    pub fine: f32,
}

/// Where something stands: grown about its own middle, then turned, leaning (degrees) and grown about `about`, a point of the
/// window, and moved by `shift`.
#[derive(Clone, Copy)]
pub struct Pose {
    pub scale: f32,
    pub about: Point<Pixels>,
    pub turn: f32,
    pub lean: f32,
    pub grow: f32,
    pub shift: Point<Pixels>,
    /// How far out of its blur words are (0..1).
    pub sharp: f32,
}

impl Default for Pose {
    fn default() -> Self {
        Pose { scale: 1.0, about: Point::default(), turn: 0.0, lean: 0.0, grow: 1.0, shift: Point::default(), sharp: 1.0 }
    }
}

impl Pose {
    /// Where `rest` stands, but for turning and leaning; it grows about `middle`.
    pub fn placed(&self, rest: Bounds<Pixels>, middle: Point<Pixels>) -> Bounds<Pixels> {
        let at = |p: Point<Pixels>| {
            let p = middle + (p - middle) * self.scale + self.shift;
            self.about + (p - self.about) * self.grow
        };
        Bounds::from_corners(at(rest.origin), at(rest.bottom_right()))
    }
}

/// Paints `picture`, which fills `rest` when nothing moves, as `pose` puts it. `middle`: what it grows about. `rows`: only this
/// part of `rest`, from the top. `soft`: a blurred picture with few pixels, which isn't worth turning piece by piece.
pub fn lay(window: &mut Window, picture: &Arc<RenderImage>, rest: Bounds<Pixels>, middle: Point<Pixels>, pose: &Pose, rows: Option<(Pixels, Pixels)>, soft: bool) {
    let b = pose.placed(rest, middle);
    let pixels = picture.size(0);
    let one = size(b.size.width / pixels.width.0.max(1) as f32, b.size.height / pixels.height.0.max(1) as f32);
    // The outermost pixels of a soft picture are clear, and drawn this large they would mix with what lies beside it in memory.
    let whole = if soft { Bounds::from_corners(b.origin + point(one.width, one.height), b.bottom_right() - point(one.width, one.height)) } else { b };
    let shown = rows.map_or(whole, |(from, upto)| pose.placed(Bounds::from_corners(point(rest.left(), from), point(rest.right(), upto)), middle)).intersect(&whole);
    let mut put = |clip: Bounds<Pixels>, by: Point<Pixels>| {
        let _ = window.paint_image(clip, Bounds::new(b.origin + by, b.size), Corners::default(), picture.clone(), 0, false);
    };
    let (sin, cos) = pose.turn.to_radians().sin_cos();
    // How far a point of the turned picture lies from where it was.
    let turned = |p: Point<Pixels>| {
        let d = p - pose.about;
        point(d.x - d.x * cos - d.y * sin, d.y + d.x * sin - d.y * cos)
    };
    if pose.turn != 0.0 && !soft {
        // Whole points of the screen, small enough that the steps from one to the next can't be seen.
        let cell = px((0.4 / sin.abs().max(0.01)).clamp(4.0, 24.0).round());
        let wide = shown.dilate(shown.size.width.max(shown.size.height) * sin.abs() * 0.5 + px(1.0));
        let from = point(wide.left().floor(), wide.top().floor());
        for row in 0..(wide.size.height / cell).ceil() as usize {
            for col in 0..(wide.size.width / cell).ceil() as usize {
                let c = Bounds::new(from + point(cell * col as f32, cell * row as f32), size(cell, cell));
                put(c, turned(c.center()));
            }
        }
    } else if pose.lean != 0.0 {
        let tan = pose.lean.to_radians().tan();
        // Whole rows of the picture's own pixels.
        let row = one.height * if soft { 1.0 } else { (px(2.0) / one.height).round().max(1.0) };
        let first = ((shown.top() - b.top()) / row).floor() as usize;
        for i in first..((shown.bottom() - b.top()) / row).ceil() as usize {
            let (top, bottom) = ((b.top() + row * i as f32).max(shown.top()), (b.top() + row * (i + 1) as f32).min(shown.bottom()));
            let by = ((top + bottom) / 2.0 - pose.about.y) * tan;
            put(Bounds::from_corners(point(shown.left() + by, top), point(shown.right() + by, bottom)), point(by, px(0.0)));
        }
    } else {
        put(shown, if soft && pose.turn != 0.0 { turned(b.center()) } else { Point::default() });
    }
}

/// A picture and where it lies from the words' own corner.
#[derive(Clone)]
struct Sheet(Arc<RenderImage>, Bounds<Pixels>);

/// A line of words as pictures.
pub struct Words {
    ink: Option<Sheet>,
    shades: Vec<Sheet>,
    /// The words blurred, for coming out of it.
    blurred: Option<Sheet>,
    pub size: Size<Pixels>,
}

/// How many letters have css's `letter-spacing` after them: the sign that asks for a letter's plain shape has none.
fn spaced(text: &str) -> f32 {
    text.chars().filter(|c| !matches!(c, '\u{fe0e}' | '\u{fe0f}')).count() as f32
}

/// The letters' own pixels, blue green red alpha, from their corner in the screen's pixels.
struct Letters {
    pixels: Vec<u8>,
    at: (i32, i32),
    size: (usize, usize),
}

fn letters(line: &LineLayout, text: &str, runs: &[(String, Hsla)], step: f32, base: f32, scale: f32, window: &Window) -> Option<Letters> {
    let mut ends = Vec::new();
    for (run, color) in runs {
        ends.push((ends.last().map_or(0, |e: &(usize, Hsla)| e.0) + run.len(), *color));
    }
    let mut all = Vec::new();
    for run in &line.runs {
        for g in &run.glyphs {
            let color = ends.iter().find(|e| g.index < e.0).map_or(white(), |e| e.1);
            let c = Rgba::from(color);
            // macOS draws light letters a little thicker (`glyph_dilation_for_color`).
            let thick = if cfg!(target_os = "macos") { (4.0 * (0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b) + 0.5).floor().clamp(0.0, 4.0) as u8 } else { 0 };
            let before = text.get(..g.index).map_or(0.0, spaced);
            let x = ((g.position.x.as_f32() + before * step) * scale * SUBPIXEL_VARIANTS_X as f32).round() / SUBPIXEL_VARIANTS_X as f32;
            let params = RenderGlyphParams {
                font_id: run.font_id,
                glyph_id: g.id,
                font_size: line.font_size,
                subpixel_variant: point((x.fract() * SUBPIXEL_VARIANTS_X as f32) as u8, 0),
                scale_factor: scale,
                is_emoji: g.is_emoji,
                subpixel_rendering: false,
                dilation: thick,
                foreground: [0, 0, 0, 255],
            };
            // A space has no pixels.
            let Ok((at, pixels)) = window.text_system().glyph_picture(&params) else { continue };
            let y = (base + g.position.y.as_f32()) * scale;
            all.push((x.trunc() as i32 + at.origin.x.0, y.round() as i32 + at.origin.y.0, at.size.width.0, at.size.height.0, [c.b, c.g, c.r].map(|v| (v * 255.0).round() as u8), c.a, g.is_emoji, pixels));
        }
    }
    let (left, top) = (all.iter().map(|g| g.0).min()? - 1, all.iter().map(|g| g.1).min()? - 1);
    let (w, h) = ((all.iter().map(|g| g.0 + g.2).max()? - left + 1) as usize, (all.iter().map(|g| g.1 + g.3).max()? - top + 1) as usize);
    // Where there is no letter the colour is the next one's all the same: a picture drawn at another size mixes neighbours.
    let row: Vec<u8> = (0..w as i32).flat_map(|x| { let c = all.iter().rev().find(|g| g.0 - left <= x).or(all.first()).map_or([0; 3], |g| g.4); [c[0], c[1], c[2], 0] }).collect();
    let mut out = row.repeat(h);
    for (x, y, gw, gh, color, strength, emoji, pixels) in all {
        for (from, to) in (0..gh).flat_map(|r| (0..gw).map(move |c| ((r * gw + c) as usize, ((y - top + r) as usize * w + (x - left + c) as usize) * 4))) {
            let pixel = if emoji { pixels.get(from * 4..from * 4 + 4).map(|p| [p[0], p[1], p[2], p[3]]) } else { pixels.get(from).map(|a| [color[0], color[1], color[2], *a]) };
            if let Some([b, g, r, a]) = pixel.map(|[b, g, r, a]| [b, g, r, (a as f32 * strength).round() as u8]).filter(|p| p[3] > out[to + 3]) {
                out[to..to + 4].copy_from_slice(&[b, g, r, a]);
            }
        }
    }
    Some(Letters { pixels: out, at: (left, top), size: (w, h) })
}

impl Letters {
    fn bounds(&self, scale: f32) -> Bounds<Pixels> {
        let p = |v: f32| px(v / scale);
        Bounds::new(point(p(self.at.0 as f32), p(self.at.1 as f32)), size(p(self.size.0 as f32), p(self.size.1 as f32)))
    }

    fn ink(&self, scale: f32) -> Option<Sheet> {
        let image = image::RgbaImage::from_raw(self.size.0 as u32, self.size.1 as u32, self.pixels.clone())?;
        Some(Sheet(Arc::new(RenderImage::new(SmallVec::from_elem(image::Frame::new(image), 1))), self.bounds(scale)))
    }

    /// Their shape in one colour, `sigma` points soft and `down` points lower: with as few pixels as that needs.
    fn soft(&self, sigma: f32, down: f32, color: Hsla, scale: f32) -> Option<Sheet> {
        let sigma = sigma * scale;
        let one = (sigma / 2.5).floor().clamp(1.0, 24.0) as usize;
        let edge = (sigma * 3.0).ceil() as usize / one + 1;
        let (w, h) = (self.size.0.div_ceil(one) + 2 * edge, self.size.1.div_ceil(one) + 2 * edge);
        let mut a = vec![0f32; w * h];
        for (i, p) in self.pixels.chunks_exact(4).enumerate().filter(|p| p.1[3] > 0) {
            a[(i / self.size.0 / one + edge) * w + i % self.size.0 / one + edge] += p[3] as f32 / 255.0;
        }
        let part = color.a / (one * one) as f32;
        a.iter_mut().for_each(|a| *a *= part);
        soften(&mut a, w, h, sigma / one as f32);
        let c = Rgba::from(color);
        let picture = stain(&a, w, h, ((c.r * 255.0) as u8, (c.g * 255.0) as u8, (c.b * 255.0) as u8))?;
        let at = |v: i32| (v as f32 - (edge * one) as f32) / scale;
        Some(Sheet(picture, Bounds::new(point(px(at(self.at.0)), px(at(self.at.1) + down)), size(px((w * one) as f32 / scale), px((h * one) as f32 / scale)))))
    }
}

/// The sigma of shadow `i` of `n`. WebKit, which draws the Mac app's pages, has its own way with them (measured): a little
/// sharper than css asks and never softer than 55, the first of several twice as soft, and those in the middle left out.
fn softness(blur: f32, i: usize, n: usize) -> Option<f32> {
    if !cfg!(target_os = "macos") {
        return Some(blur / 2.0);
    }
    match i {
        _ if i + 1 == n => Some((blur * 0.42).min(55.0)),
        0 => Some(blur * 0.85),
        _ => None,
    }
}

impl Words {
    fn new(runs: &[(String, Hsla)], look: &Look, window: &Window) -> Words {
        let text: String = runs.iter().map(|r| r.0.as_str()).collect();
        let run = TextRun { len: text.len(), font: Font { weight: look.weight, ..font(look.family.clone()) }, color: white(), background_color: None, underline: None, strikethrough: None };
        let line = window.text_system().layout_line(text.clone(), px(look.size), &[run], None);
        let (tall, step) = (px(look.size * look.tall), look.size * look.apart);
        let base = line.baseline(tall, window.scale_factor()).as_f32();
        let scale = window.scale_factor() * look.fine;
        let drawn = letters(&line, &text, runs, step, base, scale, window);
        let drawn = drawn.as_ref();
        Words {
            ink: drawn.and_then(|l| l.ink(scale)),
            shades: look.shades.iter().enumerate().rev().filter_map(|(i, s)| drawn?.soft(softness(s.blur, i, look.shades.len())?, s.down, s.color, scale)).collect(),
            blurred: drawn.filter(|_| look.blur > 0.0).and_then(|l| l.soft(look.blur, 0.0, runs.first()?.1, scale)),
            size: size(line.width + px(step * spaced(&text)), tall),
        }
    }

    fn middle(&self, at: Point<Pixels>) -> Point<Pixels> {
        at + point(self.size.width / 2.0, self.size.height / 2.0)
    }

    /// One kind of this line's pictures, on the line's own room.
    fn layer(self: &Rc<Self>, part: fn(&Words) -> &[Sheet], pose: Pose, soft: bool, strength: f32) -> Div {
        let words = self.clone();
        let drawn = canvas(|_, _, _| {}, move |b, _, window, _| {
            for s in part(&words) {
                lay(window, &s.0, Bounds::new(b.origin + s.1.origin, s.1.size), words.middle(b.origin), &pose, None, soft);
            }
        });
        div().absolute().inset_0().opacity(strength.clamp(0.0, 1.0)).child(drawn.size_full())
    }

    /// Their shadows.
    pub fn lights(self: &Rc<Self>, pose: Pose) -> Div {
        self.layer(|w| &w.shades, pose, true, 1.0)
    }

    /// The same letters filled with a gradient down the line (`background-clip: text`), its places in parts of the line's height.
    pub fn filled(&self, stops: &[(f32, Hsla)]) -> Words {
        let places: Vec<(f32, [f32; 3])> = stops.iter().map(|(at, c)| { let c = Rgba::from(*c); (*at, [c.b, c.g, c.r]) }).collect();
        let ink = self.ink.as_ref().and_then(|Sheet(picture, at)| {
            let (w, h) = (picture.size(0).width.0 as usize, picture.size(0).height.0 as usize);
            let mut pixels = picture.as_bytes(0)?.to_vec();
            for (y, row) in pixels.chunks_exact_mut(w * 4).enumerate() {
                let down = at.top() + at.size.height * ((y as f32 + 0.5) / h as f32);
                let color = frames(&places, |t| t, down / self.size.height).map(|v| (v * 255.0).round() as u8);
                row.chunks_exact_mut(4).for_each(|p| p[..3].copy_from_slice(&color));
            }
            let image = image::RgbaImage::from_raw(w as u32, h as u32, pixels)?;
            Some(Sheet(Arc::new(RenderImage::new(SmallVec::from_elem(image::Frame::new(image), 1))), *at))
        });
        Words { ink, shades: self.shades.clone(), blurred: None, size: self.size }
    }

    /// The letters. Out of the blur the soft ones lie under the sharp ones, so that they never thin out on the way.
    pub fn letters(self: &Rc<Self>, pose: Pose) -> Div {
        div()
            .absolute()
            .inset_0()
            .when(pose.sharp < 1.0, |d| d.child(self.layer(|w| w.blurred.as_slice(), pose, true, 2.0 * (1.0 - pose.sharp))))
            .child(self.layer(|w| w.ink.as_slice(), pose, false, 2.0 * pose.sharp))
    }

    /// Only the letters between two heights of the line (parts of it, from the top).
    pub fn slice(self: &Rc<Self>, pose: Pose, from: f32, upto: f32) -> Div {
        let words = self.clone();
        let drawn = canvas(|_, _, _| {}, move |b, _, window, _| {
            let y = |part: f32| b.top() + b.size.height * part;
            for s in words.ink.as_slice() {
                lay(window, &s.0, Bounds::new(b.origin + s.1.origin, s.1.size), words.middle(b.origin), &pose, Some((y(from), y(upto))), false);
            }
        });
        div().absolute().inset_0().child(drawn.size_full())
    }

    /// The line as `pose` puts it; it takes the room of the line at rest.
    pub fn view(self: &Rc<Self>, pose: Pose) -> Div {
        self.room().child(self.lights(pose)).child(self.letters(pose))
    }

    /// The line's room, with nothing in it.
    pub fn room(&self) -> Div {
        div().relative().flex_none().w(self.size.width).h(self.size.height)
    }
}

/// A line that is wider than `wide`, broken at its spaces.
pub fn wrapped(runs: &[(String, Hsla)], size: f32, weight: FontWeight, apart: f32, wide: f32, window: &Window) -> Vec<Vec<(String, Hsla)>> {
    let measure = |text: &str| {
        let run = TextRun { len: text.len(), font: Font { weight, ..font(orbiterm_ui::mono()) }, color: white(), background_color: None, underline: None, strikethrough: None };
        window.text_system().layout_line(text.to_owned(), px(size), &[run], None).width.as_f32() + size * apart * text.chars().count() as f32
    };
    let mut rows = vec![Vec::new()];
    let mut used = 0.0;
    for (text, color) in runs {
        for word in text.split_inclusive(' ') {
            if used > 0.0 && used + measure(word.trim_end()) > wide {
                rows.push(Vec::new());
                used = 0.0;
            }
            used += measure(word);
            let Some(row) = rows.last_mut() else { continue };
            match row.last_mut() {
                Some((before, c)) if *c == *color => String::push_str(before, word),
                _ => row.push((word.to_owned(), *color)),
            }
        }
    }
    rows
}

/// The pictures a takeover has made, kept while it plays.
#[derive(Default)]
pub struct Shelf {
    words: HashMap<(&'static str, usize), (String, f32, Rc<Words>)>,
    lights: HashMap<&'static str, Option<Arc<RenderImage>>>,
    halo: Option<(f32, Sheet)>,
}

impl Shelf {
    /// The words of this place, made again when they or their size have changed.
    pub fn words(&mut self, place: (&'static str, usize), runs: &[(String, Hsla)], look: impl FnOnce() -> Look, size: f32, window: &Window) -> Rc<Words> {
        let text: String = runs.iter().map(|r| r.0.as_str()).collect();
        if let Some((was, at, words)) = self.words.get(&place)
            && *was == text
            && *at == size
        {
            return words.clone();
        }
        let mut look = look();
        // A theme that draws in its own hand has no light round its letters.
        if hand::own() {
            (look.shades, look.blur) = (Vec::new(), 0.0);
        }
        let words = Rc::new(Words::new(runs, &look, window));
        self.words.insert(place, (text, size, words.clone()));
        words
    }

    /// The light round the takeover's band, `wide` points wide (css `drop-shadow(0 0 soft color)`), and its place from the band's corner.
    pub fn halo(&mut self, picture: &RenderImage, wide: f32, soft: f32, color: Hsla) -> Option<(Arc<RenderImage>, Bounds<Pixels>)> {
        if self.halo.as_ref().is_none_or(|(at, _)| *at != wide) {
            let (w, h) = (picture.size(0).width.0 as usize, picture.size(0).height.0 as usize);
            let shape = Letters { pixels: picture.as_bytes(0)?.to_vec(), at: (0, 0), size: (w, h) };
            self.halo = shape.soft(soft, 0.0, color, w as f32 / wide).map(|light| (wide, light));
        }
        self.halo.clone().map(|(_, Sheet(light, at))| (light, at))
    }

    pub fn light(&mut self, name: &'static str, stops: &[(f32, Hsla)]) -> Option<Arc<RenderImage>> {
        self.lights.entry(name).or_insert_with(|| radial(stops)).clone()
    }
}

/// css `radial-gradient(circle, ...)`: places (parts of the way out to the last one) and colours, as a square picture whose
/// sides the last one touches. Mixed as css mixes: each colour as strong as it is seen.
pub fn radial(stops: &[(f32, Hsla)]) -> Option<Arc<RenderImage>> {
    const SIDE: usize = 256;
    let far = stops.last()?.0;
    let strong = |c: Hsla| { let c = Rgba::from(c); [c.r * c.a, c.g * c.a, c.b * c.a, c.a] };
    let places: Vec<(f32, [f32; 4])> = stops.iter().map(|(at, c)| (at / far, strong(*c))).collect();
    let mut pixels = Vec::with_capacity(SIDE * SIDE * 4);
    for i in 0..SIDE * SIDE {
        let at = |v: usize| (v as f32 + 0.5) / SIDE as f32 * 2.0 - 1.0;
        let far = at(i % SIDE).hypot(at(i / SIDE));
        let [r, g, b, a] = frames(&places, |t| t, far.min(1.0));
        let byte = |v: f32| (v / a.max(0.0001) * 255.0).round().clamp(0.0, 255.0) as u8;
        pixels.extend([byte(b), byte(g), byte(r), (a * 255.0).round() as u8]);
    }
    let image = image::RgbaImage::from_raw(SIDE as u32, SIDE as u32, pixels)?;
    Some(Arc::new(RenderImage::new(SmallVec::from_elem(image::Frame::new(image), 1))))
}

/// A light of `Shelf::light` out to `far` (its two radii) round `mid`, a place in what it stands in.
pub fn shine(light: Option<Arc<RenderImage>>, mid: Point<Pixels>, far: Size<Pixels>, strength: f32) -> Div {
    let drawn = light.map(|light| canvas(|_, _, _| {}, move |b, _, window, _| lay(window, &light, b, b.center(), &Pose::default(), None, true)).size_full());
    div().absolute().left(mid.x - far.width).top(mid.y - far.height).w(far.width * 2.0).h(far.height * 2.0).opacity(strength.clamp(0.0, 1.0)).children(drawn)
}

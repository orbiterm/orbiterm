//! A CPU 2D canvas with the web's rules, for the scenes' CanvasTextures.
use crate::scene::{Texture, TextureOptions};
use anyhow::Result;
use tiny_skia as sk;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Composite {
    SourceOver,
    /// `lighter`: additive.
    Lighter,
    Copy,
    DestinationOut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Baseline {
    Top,
    Middle,
    Alphabetic,
    Bottom,
}

#[derive(Clone, Debug)]
pub enum Paint {
    /// Straight sRGB rgba, 0..255 and alpha 0..1.
    Color([u8; 3], f32),
    Linear { from: (f32, f32), to: (f32, f32), stops: Vec<(f32, [u8; 3], f32)> },
    Radial { c0: (f32, f32), r0: f32, c1: (f32, f32), r1: f32, stops: Vec<(f32, [u8; 3], f32)> },
}

/// A font from bytes (ttf/otf). `Canvas::set_font` picks one and a size in px.
#[derive(Clone)]
pub struct Font(pub(crate) std::sync::Arc<Vec<u8>>, pub(crate) u32, Option<Writer>);

/// Writes a text of this size (px) and colour that the font has no glyphs for, as the system would: with its other
/// fonts and its emoji.
pub type Writer = std::sync::Arc<dyn Fn(&str, f32, [u8; 3]) -> Option<Written> + Send + Sync>;

/// What a [`Writer`] made.
pub struct Written {
    /// How far the pen went.
    pub width: f32,
    /// Where the picture's top left corner is, from the pen on the baseline.
    pub at: (f32, f32),
    pub size: (u32, u32),
    /// Straight RGBA8.
    pub rgba: Vec<u8>,
}

impl Font {
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Font> {
        Font::from_collection(bytes, 0)
    }
    /// One face of a font collection (.ttc), or of a plain font with index 0.
    pub fn from_collection(bytes: Vec<u8>, index: u32) -> Result<Font> {
        ttf_parser::Face::parse(&bytes, index)?;
        Ok(Font(std::sync::Arc::new(bytes), index, None))
    }
    /// Who writes what this font has no glyphs for.
    pub fn with_writer(self, writer: Writer) -> Font {
        Font(self.0, self.1, Some(writer))
    }
    fn foreign(&self, text: &str) -> Option<&Writer> {
        let writer = self.2.as_ref()?;
        let face = ttf_parser::Face::parse(&self.0, self.1).ok()?;
        text.chars().any(|ch| face.glyph_index(ch).is_none()).then_some(writer)
    }
    pub fn has_glyph(&self, ch: char) -> bool {
        ttf_parser::Face::parse(&self.0, self.1).ok().and_then(|f| f.glyph_index(ch)).is_some()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    Butt,
    Round,
    Square,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Join {
    Miter,
    Round,
    Bevel,
}

#[derive(Clone)]
struct State {
    fill: Paint,
    stroke: Paint,
    line_width: f32,
    cap: Cap,
    join: Join,
    miter: f32,
    dash: Vec<f32>,
    dash_offset: f32,
    alpha: f32,
    composite: Composite,
    shadow_blur: f32,
    shadow_color: ([u8; 3], f32),
    shadow_offset: (f32, f32),
    font: Option<Font>,
    px: f32,
    align: Align,
    baseline: Baseline,
    ctm: sk::Transform,
    clip: Option<sk::Mask>,
}

/// One drawing call, ready to be replayed (once for the shadow, once for the shape).
enum Op<'a> {
    Fill(&'a sk::Path),
    Stroke(&'a sk::Path),
    Pixmap(sk::PixmapRef<'a>, sk::Transform),
}

pub struct Canvas {
    pub width: u32,
    pub height: u32,
    pix: sk::Pixmap,
    st: State,
    stack: Vec<State>,
    path: Vec<Seg>,
    cur: Option<(f32, f32)>,
    start: Option<(f32, f32)>,
}

#[derive(Clone, Copy)]
enum Seg {
    M(f32, f32),
    L(f32, f32),
    Q(f32, f32, f32, f32),
    C(f32, f32, f32, f32, f32, f32),
    Z,
}

fn color(rgb: [u8; 3], a: f32) -> sk::Color {
    sk::Color::from_rgba8(rgb[0], rgb[1], rgb[2], (a.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn stops(s: &[(f32, [u8; 3], f32)], alpha: f32) -> Vec<sk::GradientStop> {
    s.iter().map(|(p, c, a)| sk::GradientStop::new(p.clamp(0.0, 1.0), color(*c, a * alpha))).collect()
}

fn shader(p: &Paint, alpha: f32) -> Option<sk::Shader<'static>> {
    match p {
        Paint::Color(c, a) => Some(sk::Shader::SolidColor(color(*c, a * alpha))),
        Paint::Linear { from, to, stops: s } => {
            if s.is_empty() {
                return None;
            }
            sk::LinearGradient::new(
                sk::Point::from_xy(from.0, from.1),
                sk::Point::from_xy(to.0, to.1),
                stops(s, alpha),
                sk::SpreadMode::Pad,
                sk::Transform::identity(),
            )
        }
        Paint::Radial { c0, r0, c1, r1, stops: s } => {
            if s.is_empty() {
                return None;
            }
            // Only a start circle of radius 0 exists in tiny-skia; a ring start is mapped onto the stops of a concentric gradient.
            let mut st = s.clone();
            if *r0 > 0.0 && *r1 > *r0 {
                let k = r0 / r1;
                for e in st.iter_mut() {
                    e.0 = k + e.0 * (1.0 - k);
                }
                st.insert(0, (0.0, s[0].1, s[0].2));
                if k > 0.0 {
                    st.insert(1, (k, s[0].1, s[0].2));
                }
            }
            sk::RadialGradient::new(
                sk::Point::from_xy(if *r0 > 0.0 { c1.0 } else { c0.0 }, if *r0 > 0.0 { c1.1 } else { c0.1 }),
                sk::Point::from_xy(c1.0, c1.1),
                r1.max(1e-4),
                stops(&st, alpha),
                sk::SpreadMode::Pad,
                sk::Transform::identity(),
            )
        }
    }
}

fn blend(c: Composite) -> sk::BlendMode {
    match c {
        Composite::SourceOver => sk::BlendMode::SourceOver,
        Composite::Lighter => sk::BlendMode::Plus,
        Composite::Copy => sk::BlendMode::Source,
        Composite::DestinationOut => sk::BlendMode::DestinationOut,
    }
}

impl State {
    fn new() -> State {
        State {
            fill: Paint::Color([0, 0, 0], 1.0),
            stroke: Paint::Color([0, 0, 0], 1.0),
            line_width: 1.0,
            cap: Cap::Butt,
            join: Join::Miter,
            miter: 10.0,
            dash: vec![],
            dash_offset: 0.0,
            alpha: 1.0,
            composite: Composite::SourceOver,
            shadow_blur: 0.0,
            shadow_color: ([0, 0, 0], 0.0),
            shadow_offset: (0.0, 0.0),
            font: None,
            px: 10.0,
            align: Align::Left,
            baseline: Baseline::Alphabetic,
            ctm: sk::Transform::identity(),
            clip: None,
        }
    }
}

fn path_of(segs: &[Seg]) -> Option<sk::Path> {
    let mut pb = sk::PathBuilder::new();
    for s in segs {
        match *s {
            Seg::M(x, y) => pb.move_to(x, y),
            Seg::L(x, y) => pb.line_to(x, y),
            Seg::Q(a, b, x, y) => pb.quad_to(a, b, x, y),
            Seg::C(a, b, c, d, x, y) => pb.cubic_to(a, b, c, d, x, y),
            Seg::Z => pb.close(),
        }
    }
    pb.finish()
}

const TEXT_GAMMA_LIGHT: f32 = 0.35;
const TEXT_GAMMA_DARK: f32 = 1.0;

/// A gaussian blur of the alpha-only layer over a region.
fn blur_alpha(a: &mut [f32], w: usize, h: usize, sigma: f32) {
    if sigma <= 0.0 {
        return;
    }
    let r = (sigma * 3.0).ceil() as i32;
    let mut k: Vec<f32> = (-r..=r).map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp()).collect();
    let sum: f32 = k.iter().sum();
    k.iter_mut().for_each(|v| *v /= sum);
    let mut tmp = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut s = 0.0;
            for (i, kv) in k.iter().enumerate() {
                let xx = x as i32 + i as i32 - r;
                if xx >= 0 && (xx as usize) < w {
                    s += a[y * w + xx as usize] * kv;
                }
            }
            tmp[y * w + x] = s;
        }
    }
    for y in 0..h {
        for x in 0..w {
            let mut s = 0.0;
            for (i, kv) in k.iter().enumerate() {
                let yy = y as i32 + i as i32 - r;
                if yy >= 0 && (yy as usize) < h {
                    s += tmp[yy as usize * w + x] * kv;
                }
            }
            a[y * w + x] = s;
        }
    }
}

impl Canvas {
    pub fn new(width: u32, height: u32) -> Canvas {
        Canvas {
            width,
            height,
            pix: sk::Pixmap::new(width.max(1), height.max(1)).expect("canvas size"),
            st: State::new(),
            stack: vec![],
            path: vec![],
            cur: None,
            start: None,
        }
    }

    pub fn clear_rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let Some(r) = sk::Rect::from_xywh(x, y, w, h) else { return };
        let mut p = sk::Paint::default();
        p.blend_mode = sk::BlendMode::Clear;
        p.anti_alias = true;
        self.pix.fill_rect(r, &p, self.st.ctm, self.st.clip.as_ref());
    }
    pub fn set_fill(&mut self, paint: Paint) {
        self.st.fill = paint;
    }
    pub fn set_stroke(&mut self, paint: Paint) {
        self.st.stroke = paint;
    }
    pub fn set_line_width(&mut self, w: f32) {
        if w > 0.0 && w.is_finite() {
            self.st.line_width = w;
        }
    }
    pub fn set_line_cap(&mut self, c: Cap) {
        self.st.cap = c;
    }
    pub fn set_line_join(&mut self, j: Join) {
        self.st.join = j;
    }
    pub fn set_miter_limit(&mut self, m: f32) {
        if m > 0.0 {
            self.st.miter = m;
        }
    }
    pub fn set_line_dash(&mut self, dash: &[f32], offset: f32) {
        // an odd list repeats itself, a negative or all-zero one is ignored
        if dash.iter().any(|d| *d < 0.0 || !d.is_finite()) || dash.iter().all(|d| *d == 0.0) {
            self.st.dash.clear();
            return;
        }
        let mut d = dash.to_vec();
        if d.len() % 2 == 1 {
            d.extend_from_slice(dash);
        }
        self.st.dash = d;
        self.st.dash_offset = offset;
    }
    pub fn set_global_alpha(&mut self, a: f32) {
        if (0.0..=1.0).contains(&a) {
            self.st.alpha = a;
        }
    }
    pub fn set_composite(&mut self, c: Composite) {
        self.st.composite = c;
    }
    pub fn set_shadow(&mut self, blur: f32, color: ([u8; 3], f32), offset: (f32, f32)) {
        self.st.shadow_blur = blur.max(0.0);
        self.st.shadow_color = color;
        self.st.shadow_offset = offset;
    }
    pub fn set_font(&mut self, font: &Font, px: f32) {
        self.st.font = Some(font.clone());
        self.st.px = px;
    }
    pub fn set_text_align(&mut self, a: Align) {
        self.st.align = a;
    }
    pub fn set_text_baseline(&mut self, b: Baseline) {
        self.st.baseline = b;
    }
    pub fn save(&mut self) {
        self.stack.push(self.st.clone());
    }
    pub fn restore(&mut self) {
        if let Some(s) = self.stack.pop() {
            self.st = s;
        }
    }
    pub fn translate(&mut self, x: f32, y: f32) {
        self.st.ctm = self.st.ctm.pre_translate(x, y);
    }
    pub fn rotate(&mut self, rad: f32) {
        let (s, c) = rad.sin_cos();
        self.st.ctm = self.st.ctm.pre_concat(sk::Transform::from_row(c, s, -s, c, 0.0, 0.0));
    }
    pub fn scale(&mut self, x: f32, y: f32) {
        self.st.ctm = self.st.ctm.pre_scale(x, y);
    }
    /// The whole matrix at once, as the web's `setTransform(a, b, c, d, e, f)`.
    pub fn set_transform(&mut self, a: f32, b: f32, c: f32, d: f32, e: f32, f: f32) {
        self.st.ctm = sk::Transform::from_row(a, b, c, d, e, f);
    }
    pub fn begin_path(&mut self) {
        self.path.clear();
        self.cur = None;
        self.start = None;
    }
    pub fn move_to(&mut self, x: f32, y: f32) {
        self.path.push(Seg::M(x, y));
        self.cur = Some((x, y));
        self.start = Some((x, y));
    }
    fn ensure(&mut self, x: f32, y: f32) {
        if self.cur.is_none() {
            self.move_to(x, y);
        }
    }
    pub fn line_to(&mut self, x: f32, y: f32) {
        if self.cur.is_none() {
            self.move_to(x, y);
        } else {
            self.path.push(Seg::L(x, y));
            self.cur = Some((x, y));
        }
    }
    pub fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.ensure(cx, cy);
        self.path.push(Seg::Q(cx, cy, x, y));
        self.cur = Some((x, y));
    }
    pub fn bezier_to(&mut self, c1x: f32, c1y: f32, c2x: f32, c2y: f32, x: f32, y: f32) {
        self.ensure(c1x, c1y);
        self.path.push(Seg::C(c1x, c1y, c2x, c2y, x, y));
        self.cur = Some((x, y));
    }
    pub fn arc(&mut self, x: f32, y: f32, r: f32, start: f32, end: f32, ccw: bool) {
        if r < 0.0 {
            return;
        }
        let tau = std::f32::consts::TAU;
        let mut sweep = end - start;
        if !ccw {
            if sweep >= tau {
                sweep = tau;
            } else {
                sweep = sweep.rem_euclid(tau);
            }
        } else if sweep <= -tau {
            sweep = -tau;
        } else {
            sweep = -((-sweep).rem_euclid(tau));
        }
        let p0 = (x + r * start.cos(), y + r * start.sin());
        self.line_to(p0.0, p0.1);
        if r == 0.0 {
            return;
        }
        let n = (sweep.abs() / (std::f32::consts::FRAC_PI_2)).ceil().max(1.0) as usize;
        let da = sweep / n as f32;
        let k = 4.0 / 3.0 * (da / 4.0).tan();
        let mut a = start;
        for _ in 0..n {
            let (s0, c0) = a.sin_cos();
            let (s1, c1) = (a + da).sin_cos();
            self.path.push(Seg::C(
                x + r * (c0 - k * s0),
                y + r * (s0 + k * c0),
                x + r * (c1 + k * s1),
                y + r * (s1 - k * c1),
                x + r * c1,
                y + r * s1,
            ));
            a += da;
        }
        self.cur = Some((x + r * a.cos(), y + r * a.sin()));
    }
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.move_to(x, y);
        self.line_to(x + w, y);
        self.line_to(x + w, y + h);
        self.line_to(x, y + h);
        self.close_path();
    }
    pub fn close_path(&mut self) {
        if self.cur.is_some() {
            self.path.push(Seg::Z);
            self.cur = self.start;
        }
    }

    fn stroke_style(&self) -> sk::Stroke {
        let mut s = sk::Stroke::default();
        s.width = self.st.line_width;
        s.line_cap = match self.st.cap {
            Cap::Butt => sk::LineCap::Butt,
            Cap::Round => sk::LineCap::Round,
            Cap::Square => sk::LineCap::Square,
        };
        s.line_join = match self.st.join {
            Join::Miter => sk::LineJoin::Miter,
            Join::Round => sk::LineJoin::Round,
            Join::Bevel => sk::LineJoin::Bevel,
        };
        s.miter_limit = self.st.miter;
        if !self.st.dash.is_empty() {
            s.dash = sk::StrokeDash::new(self.st.dash.clone(), self.st.dash_offset);
        }
        s
    }

    fn apply(&mut self, op: Op, paint_src: &Paint, with_shadow: bool) {
        let st = &self.st;
        let Some(sh) = shader(paint_src, st.alpha) else {
            if let Op::Pixmap(..) = op {
            } else {
                return;
            }
            return self.apply_pixmap(op, with_shadow);
        };
        let mut paint = sk::Paint::default();
        paint.shader = sh;
        paint.anti_alias = true;
        paint.blend_mode = blend(st.composite);
        let stroke = self.stroke_style();
        let ctm = st.ctm;
        let clip = st.clip.clone();
        let draw = |pm: &mut sk::Pixmap, p: &sk::Paint, mask: Option<&sk::Mask>| match &op {
            Op::Fill(path) => pm.fill_path(path, p, sk::FillRule::Winding, ctm, mask),
            Op::Stroke(path) => pm.stroke_path(path, p, &stroke, ctm, mask),
            Op::Pixmap(..) => {}
        };
        if with_shadow {
            self.shadow(|pm| {
                let mut p2 = paint.clone();
                p2.blend_mode = sk::BlendMode::SourceOver;
                draw(pm, &p2, None);
            });
        }
        draw(&mut self.pix, &paint, clip.as_ref());
    }

    fn apply_pixmap(&mut self, op: Op, with_shadow: bool) {
        let Op::Pixmap(src, tf) = op else { return };
        let mut pp = sk::PixmapPaint::default();
        pp.opacity = self.st.alpha;
        pp.blend_mode = blend(self.st.composite);
        pp.quality = sk::FilterQuality::Bilinear;
        let clip = self.st.clip.clone();
        if with_shadow {
            self.shadow(|pm| {
                let mut p2 = pp;
                p2.blend_mode = sk::BlendMode::SourceOver;
                pm.draw_pixmap(0, 0, src, &p2, tf, None);
            });
        }
        self.pix.draw_pixmap(0, 0, src, &pp, tf, clip.as_ref());
    }

    /// The web's shadow: the shape's alpha, tinted, blurred with sigma = blur / 2, moved by the offset (not by the matrix),
    /// drawn under the shape with the same composite and clip.
    fn shadow(&mut self, render: impl FnOnce(&mut sk::Pixmap)) {
        let (rgb, a) = self.st.shadow_color;
        let (blur, off) = (self.st.shadow_blur, self.st.shadow_offset);
        if a <= 0.0 || (blur <= 0.0 && off == (0.0, 0.0)) {
            return;
        }
        let (w, h) = (self.pix.width() as usize, self.pix.height() as usize);
        let mut layer = sk::Pixmap::new(w as u32, h as u32).unwrap();
        render(&mut layer);
        let mut alpha: Vec<f32> = layer.data().chunks(4).map(|p| p[3] as f32 / 255.0).collect();
        blur_alpha(&mut alpha, w, h, blur / 2.0);
        let mut sh = sk::Pixmap::new(w as u32, h as u32).unwrap();
        let (cr, cg, cb) = (rgb[0] as f32 / 255.0 * a, rgb[1] as f32 / 255.0 * a, rgb[2] as f32 / 255.0 * a);
        for (i, px) in sh.data_mut().chunks_mut(4).enumerate() {
            let k = alpha[i];
            px[0] = (cr * k * 255.0).round() as u8;
            px[1] = (cg * k * 255.0).round() as u8;
            px[2] = (cb * k * 255.0).round() as u8;
            px[3] = (a * k * 255.0).round() as u8;
        }
        let mut pp = sk::PixmapPaint::default();
        pp.blend_mode = blend(self.st.composite);
        let clip = self.st.clip.clone();
        self.pix.draw_pixmap(off.0.round() as i32, off.1.round() as i32, sh.as_ref(), &pp, sk::Transform::identity(), clip.as_ref());
    }

    pub fn fill(&mut self) {
        let Some(p) = path_of(&self.path) else { return };
        let paint = self.st.fill.clone();
        self.apply(Op::Fill(&p), &paint, true);
    }
    pub fn stroke(&mut self) {
        let Some(p) = path_of(&self.path) else { return };
        let paint = self.st.stroke.clone();
        self.apply(Op::Stroke(&p), &paint, true);
    }
    pub fn clip(&mut self) {
        let Some(p) = path_of(&self.path) else { return };
        let (w, h) = (self.pix.width(), self.pix.height());
        match self.st.clip.as_mut() {
            Some(m) => m.intersect_path(&p, sk::FillRule::Winding, true, self.st.ctm),
            None => {
                let mut m = sk::Mask::new(w, h).unwrap();
                m.fill_path(&p, sk::FillRule::Winding, true, self.st.ctm);
                self.st.clip = Some(m);
            }
        }
    }
    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let Some(r) = sk::Rect::from_xywh(x, y, w, h) else { return };
        let p = sk::PathBuilder::from_rect(r);
        let paint = self.st.fill.clone();
        self.apply(Op::Fill(&p), &paint, true);
    }
    pub fn stroke_rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let Some(r) = sk::Rect::from_xywh(x, y, w, h) else { return };
        let p = sk::PathBuilder::from_rect(r);
        let paint = self.st.stroke.clone();
        self.apply(Op::Stroke(&p), &paint, true);
    }

    fn glyph_run(&self, text: &str) -> Option<(Vec<sk::Path>, Vec<f32>, f32)> {
        let font = self.st.font.as_ref()?;
        let face = ttf_parser::Face::parse(&font.0, font.1).ok()?;
        let scale = self.st.px / face.units_per_em() as f32;
        let mut x = 0.0f32;
        let (mut paths, mut xs) = (vec![], vec![]);
        let mut prev: Option<ttf_parser::GlyphId> = None;
        for ch in text.chars() {
            let gid = face.glyph_index(ch).unwrap_or(ttf_parser::GlyphId(0));
            if let (Some(p), Some(kern)) = (prev, face.tables().kern) {
                for sub in kern.subtables {
                    if sub.horizontal && !sub.variable {
                        if let Some(k) = sub.glyphs_kerning(p, gid) {
                            x += k as f32 * scale;
                            break;
                        }
                    }
                }
            }
            let mut b = Outline(sk::PathBuilder::new(), scale);
            if face.outline_glyph(gid, &mut b).is_some() {
                if let Some(p) = b.0.finish() {
                    paths.push(p);
                    xs.push(x);
                }
            }
            x += face.glyph_hor_advance(gid).unwrap_or(0) as f32 * scale;
            prev = Some(gid);
        }
        Some((paths, xs, x))
    }

    /// Where the text starts: the horizontal shift for the alignment and the baseline's vertical shift, as Chrome works them out.
    fn text_origin(&self, width: f32) -> (f32, f32) {
        let dx = match self.st.align {
            Align::Left => 0.0,
            Align::Center => -width / 2.0,
            Align::Right => -width,
        };
        // Chrome's top / middle / bottom use the font's typographic ascent and descent, scaled so they add up to the em
        let (mut asc, mut desc) = (0.0, 0.0);
        if let Some(font) = &self.st.font {
            if let Ok(face) = ttf_parser::Face::parse(&font.0, font.1) {
                let (a, d) = match (face.typographic_ascender(), face.typographic_descender()) {
                    (Some(a), Some(d)) if a as i32 - d as i32 > 0 => (a as f32, -(d as f32)),
                    _ => (face.ascender() as f32, -(face.descender() as f32)),
                };
                let k = self.st.px / (a + d);
                asc = a * k;
                desc = d * k;
            }
        }
        let dy = match self.st.baseline {
            Baseline::Alphabetic => 0.0,
            Baseline::Top => asc,
            Baseline::Middle => (asc - desc) / 2.0,
            Baseline::Bottom => -desc,
        };
        (dx, dy)
    }

    /// The text as the font's writer has it, if the font can't write it itself.
    fn written(&self, text: &str, color: [u8; 3]) -> Option<Written> {
        self.st.font.as_ref()?.foreign(text)?(text, self.st.px, color)
    }

    fn text_op(&mut self, text: &str, x: f32, y: f32, stroke: bool) {
        if !stroke {
            let color = if let Paint::Color(c, _) = &self.st.fill { *c } else { [255; 3] };
            if let Some(w) = self.written(text, color) {
                let (dx, dy) = self.text_origin(w.width);
                self.draw_image(&w.rgba, w.size.0, w.size.1, x + dx + w.at.0, y + dy + w.at.1, w.size.0 as f32, w.size.1 as f32);
                return;
            }
        }
        let Some((paths, xs, width)) = self.glyph_run(text) else { return };
        let (dx, dy) = self.text_origin(width);
        let mut pb = sk::PathBuilder::new();
        for (p, gx) in paths.iter().zip(xs) {
            if let Some(q) = p.clone().transform(sk::Transform::from_translate(x + dx + gx, y + dy)) {
                pb.push_path(&q);
            }
        }
        let Some(all) = pb.finish() else { return };
        if stroke {
            let paint = self.st.stroke.clone();
            self.apply(Op::Stroke(&all), &paint, true);
        } else {
            // glyph coverage is bent the way Chrome's text rasteriser does for light and dark text
            let paint = self.st.fill.clone();
            let lum = match &paint {
                Paint::Color(c, _) => (0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32) / 255.0,
                _ => 0.5,
            };
            let gamma = TEXT_GAMMA_LIGHT + (TEXT_GAMMA_DARK - TEXT_GAMMA_LIGHT) * (1.0 - lum);
            let (w, h) = (self.pix.width(), self.pix.height());
            let mut cover = sk::Pixmap::new(w, h).unwrap();
            let mut wp = sk::Paint::default();
            wp.set_color_rgba8(255, 255, 255, 255);
            wp.anti_alias = true;
            cover.fill_path(&all, &wp, sk::FillRule::Winding, self.st.ctm, None);
            let mut mask = sk::Mask::new(w, h).unwrap();
            for (m, p) in mask.data_mut().iter_mut().zip(cover.data().chunks(4)) {
                *m = ((p[3] as f32 / 255.0).powf(gamma) * 255.0).round() as u8;
            }
            if let Some(c) = &self.st.clip {
                for (m, k) in mask.data_mut().iter_mut().zip(c.data()) {
                    *m = ((*m as u32 * *k as u32 + 127) / 255) as u8;
                }
            }
            let Some(mut sh) = shader(&paint, self.st.alpha) else { return };
            let mut p = sk::Paint::default();
            p.shader = sh.clone();
            p.anti_alias = true;
            // the shadow goes first, from the plain outline
            let ctm = self.st.ctm;
            self.shadow(|pm| pm.fill_path(&all, &p, sk::FillRule::Winding, ctm, None));
            // the gradient was given in the text's own space, so it keeps the matrix
            sh.transform(ctm);
            p.shader = sh;
            p.blend_mode = blend(self.st.composite);
            let full = sk::Rect::from_xywh(0.0, 0.0, w as f32, h as f32).unwrap();
            self.pix.fill_rect(full, &p, sk::Transform::identity(), Some(&mask));
        }
    }
    pub fn fill_text(&mut self, text: &str, x: f32, y: f32) {
        self.text_op(text, x, y, false);
    }
    pub fn stroke_text(&mut self, text: &str, x: f32, y: f32) {
        self.text_op(text, x, y, true);
    }
    pub fn measure_text(&self, text: &str) -> f32 {
        if let Some(w) = self.written(text, [255; 3]) {
            return w.width;
        }
        self.glyph_run(text).map(|r| r.2).unwrap_or(0.0)
    }

    /// Draw another canvas (or part of it): source rect then destination rect.
    pub fn draw_canvas(&mut self, src: &Canvas, sx: f32, sy: f32, sw: f32, sh: f32, dx: f32, dy: f32, dw: f32, dh: f32) {
        let src = src.pix.clone();
        self.blit(src.as_ref(), sx, sy, sw, sh, dx, dy, dw, dh);
    }
    /// Straight (not premultiplied) RGBA8.
    pub fn draw_image(&mut self, rgba: &[u8], w: u32, h: u32, dx: f32, dy: f32, dw: f32, dh: f32) {
        let Some(mut pm) = sk::Pixmap::new(w, h) else { return };
        if rgba.len() < (w * h * 4) as usize {
            return;
        }
        for (d, s) in pm.data_mut().chunks_mut(4).zip(rgba.chunks(4)) {
            let a = s[3] as u32;
            let m = |c: u8| ((c as u32 * a + 127) / 255) as u8;
            d.copy_from_slice(&[m(s[0]), m(s[1]), m(s[2]), s[3]]);
        }
        self.blit(pm.as_ref(), 0.0, 0.0, w as f32, h as f32, dx, dy, dw, dh);
    }

    fn blit(&mut self, src: sk::PixmapRef, sx: f32, sy: f32, sw: f32, sh: f32, dx: f32, dy: f32, dw: f32, dh: f32) {
        if sw == 0.0 || sh == 0.0 {
            return;
        }
        let ir = sk::IntRect::from_xywh(sx.floor() as i32, sy.floor() as i32, sw.ceil().max(1.0) as u32, sh.ceil().max(1.0) as u32);
        let Some(ir) = ir else { return };
        let Some(part) = src.clone_rect(ir) else { return };
        let (kx, ky) = (dw / sw, dh / sh);
        let tf = self.st.ctm.pre_concat(sk::Transform::from_row(kx, 0.0, 0.0, ky, dx, dy));
        self.apply_pixmap(Op::Pixmap(part.as_ref(), tf), true);
    }

    /// Straight RGBA8, rows top to bottom.
    pub fn rgba(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pix.data().len());
        for p in self.pix.data().chunks(4) {
            let a = p[3] as u32;
            if a == 0 {
                out.extend_from_slice(&[0, 0, 0, 0]);
            } else if a == 255 {
                out.extend_from_slice(p);
            } else {
                let un = |c: u8| (((c as u32 * 255) + a / 2) / a).min(255) as u8;
                out.extend_from_slice(&[un(p[0]), un(p[1]), un(p[2]), p[3]]);
            }
        }
        out
    }
    /// A texture from this canvas (premultiplied handled); refresh later with [`Canvas::update_texture`].
    pub fn to_texture(&self, options: TextureOptions) -> Texture {
        Texture::from_rgba8(self.width, self.height, self.rgba(), options)
    }
    pub fn update_texture(&self, texture: &Texture) {
        texture.update_rgba(self.width, self.height, self.rgba());
    }
}

struct Outline(sk::PathBuilder, f32);

impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x * self.1, -y * self.1);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x * self.1, -y * self.1);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to(x1 * self.1, -y1 * self.1, x * self.1, -y * self.1);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic_to(x1 * self.1, -y1 * self.1, x2 * self.1, -y2 * self.1, x * self.1, -y * self.1);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

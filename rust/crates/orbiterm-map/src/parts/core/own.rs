//! The core on a map cut into cells: its rings in characters, or a ring of strands round a dark middle (Marcus7z).
use super::{C, CoreStats, K, RC, REACH, S, SF};
use crate::parts::theme::{Drawn, MapTheme};
use crate::parts::util::{Fonts, Rgb8, paint, paint8, rng, tex_opts, to_rgb8};
use crate::sim::base::TAU;
use orbiterm_gpu::Vec3;
use orbiterm_gpu::canvas::{Align, Baseline, Canvas, Paint};
use orbiterm_gpu::scene::{Blending, Material, Node, NodeId, Scene, Texture};
use std::f32::consts::{FRAC_PI_2, PI};

/// The ring of strands has a picture of its own: its side, the ring's middle line and half its width, how far out the
/// strands thrown off it go, and how many there are of both. All in the other pictures' pixels.
const RING: u32 = 768;
const MID: f32 = RC * 1.62;
const HALF: f32 = RC * 0.48;
const FROM: f32 = RC * 2.16;
const TO: f32 = RC * 2.62;
const STRANDS: usize = 360;
const RAYS: usize = 90;

const FAILED: Rgb8 = [255, 90, 110];

/// Whose colour is at `u` (0..1) of a ring shared among the tools by their calls.
struct Shares(Vec<(f32, Rgb8)>);

impl Shares {
    fn new(by_cat: &[(Rgb8, f32)]) -> Shares {
        let total: f32 = by_cat.iter().map(|c| c.1).sum();
        let mut sum = 0.0;
        Shares(
            by_cat
                .iter()
                .filter(|c| c.1 > 0.0)
                .map(|(color, v)| {
                    sum += v;
                    (sum / total, *color)
                })
                .collect(),
        )
    }
    fn at(&self, u: f32) -> Option<Rgb8> {
        self.0.iter().find(|(to, _)| u <= *to).map(|x| x.1)
    }
}

/// Characters round a circle: `count` of them from the top, each with its colour by its place (0..1).
fn letters_round(x: &mut Canvas, fonts: &Fonts, r: f32, count: usize, px: f32, at: impl Fn(f32) -> (char, Rgb8, f32)) {
    x.set_font(&fonts.bold, px);
    let mut colors: Vec<(Rgb8, f32)> = Vec::new();
    let mut letters: Vec<Vec<(char, f32, f32)>> = Vec::new();
    for i in 0..count {
        let u = (i as f32 + 0.5) / count as f32;
        let (letter, color, strong) = at(u);
        let n = colors.iter().position(|c| *c == (color, strong)).unwrap_or_else(|| {
            colors.push((color, strong));
            letters.push(Vec::new());
            colors.len() - 1
        });
        let (s, c) = (u * TAU - FRAC_PI_2).sin_cos();
        letters[n].push((letter, C + c * r, C + s * r));
    }
    for ((color, strong), letters) in colors.into_iter().zip(letters) {
        x.set_fill(paint8(color, strong));
        x.fill_letters(&letters);
    }
}

/// The core's pictures on such a map, there only while the theme asks for them.
pub(super) struct OwnCore {
    theme: MapTheme,
    /// The three rings of characters, or the ring of strands; `key`: what they were drawn from.
    rings: Canvas,
    key: String,
    /// The strands turn slowly, on a sprite of their own.
    turning: Option<(NodeId, Material, Texture)>,
}

impl OwnCore {
    /// `world`: how wide the core's own pictures are on the map.
    pub fn new(scene: &mut Scene, group: NodeId, world: f32, theme: &MapTheme) -> Option<OwnCore> {
        let side = match theme.drawn {
            Drawn::Light => return None,
            Drawn::Letters => S,
            Drawn::Dots => RING,
        };
        let rings = Canvas::new(side, side);
        let turning = (theme.drawn == Drawn::Dots).then(|| {
            let texture = rings.to_texture(tex_opts());
            let material = Material::sprite(texture.clone());
            {
                let mut d = material.write();
                (d.transparent, d.depth_write, d.blending) = (true, false, Blending::Additive);
            }
            let mut node = Node::sprite(material.clone());
            node.scale = Vec3::splat(world * RING as f32 / SF);
            (scene.add_child(group, node), material, texture)
        });
        Some(OwnCore { theme: theme.clone(), rings, key: String::new(), turning })
    }
    pub fn remove(self, scene: &mut Scene) {
        if let Some((node, ..)) = self.turning {
            scene.remove(node);
        }
    }
    /// How far out the dark disc behind it goes.
    pub fn reach(&self) -> f32 {
        if self.turning.is_some() { MID + HALF } else { REACH }
    }
    pub fn turn(&self, angle: f32) {
        if let Some((_, material, _)) = &self.turning {
            material.write().rotation = -angle;
        }
    }
    /// The rings of characters onto `body`, whose middle the core writes itself; or the strands, and all that stands in them.
    pub fn draw(&mut self, body: &mut Canvas, fonts: &Fonts, t: &CoreStats, by_cat: &[(Rgb8, f32)], num: f32) {
        let shares = Shares::new(by_cat);
        if self.turning.is_some() {
            self.draw_strands(t, &shares);
            self.draw_middle(body, fonts, t, num);
        } else {
            self.letter_rings(fonts, t, &shares);
            body.draw_canvas(&self.rings, 0.0, 0.0, SF, SF, 0.0, 0.0, SF, SF);
        }
    }

    /// The three rings in characters: the tools' shares, the calls that worked, the cache.
    fn letter_rings(&mut self, fonts: &Fonts, t: &CoreStats, shares: &Shares) {
        let key = format!("{:?}|{:.3}|{:.2}", shares.0, t.ok_rate, t.cache_hit);
        if key == self.key {
            return;
        }
        self.key = key;
        let (x, p) = (&mut self.rings, &self.theme);
        let (dim, accent) = (to_rgb8(p.txt2), to_rgb8(p.accent));
        x.clear_rect(0.0, 0.0, SF, SF);
        letters_round(x, fonts, RC + 5.0 * K, 72, 24.0, |u| shares.at(u).map_or(('#', dim, 0.35), |c| ('#', c, 1.0)));
        letters_round(x, fonts, RC - 6.0 * K, 60, 20.0, |u| if u <= t.ok_rate { ('=', [95, 241, 195], 1.0) } else { ('x', [255, 90, 125], 1.0) });
        letters_round(x, fonts, RC - 14.0 * K, 52, 18.0, |u| if u <= t.cache_hit { ('+', accent, 1.0) } else { ('.', dim, 0.35) });
    }

    /// The ring, drawn smooth: the map's small squares make the dots of it. Each strand goes once over the ring, turning a
    /// little as it goes, in the colour of a tool, by the tools' shares; as many red ones as there are calls that failed.
    /// The rays are the last half hour, a minute to three of them, clockwise from the top.
    fn draw_strands(&mut self, t: &CoreStats, shares: &Shares) {
        let key = format!("{:?}|{:.2}|{:?}", shares.0.iter().map(|(to, c)| ((to * 100.0).round(), c)).collect::<Vec<_>>(), t.ok_rate, t.minutes);
        if key == self.key {
            return;
        }
        self.key = key;
        let x = &mut self.rings;
        let (m, mut r) = (RING as f32 / 2.0, rng(11));
        let most = t.minutes.iter().copied().fold(1.0, f32::max);
        x.clear_rect(0.0, 0.0, RING as f32, RING as f32);
        x.set_line_width(3.4);
        for i in 0..STRANDS {
            let at = i as f32 / STRANDS as f32;
            let (pick, glow, turn) = (r.next(), 0.25 + 0.75 * r.next().powf(1.6), 0.5 + r.next() * 0.35);
            let color = if r.next() > t.ok_rate {
                FAILED
            } else if pick < 0.68 {
                shares.at((at + (r.next() - 0.5) * 0.05 + 1.0) % 1.0).unwrap_or([141, 127, 184])
            } else if pick < 0.9 {
                [185, 155, 255]
            } else {
                [244, 239, 255]
            };
            strand(x, m, at * TAU, turn, color, glow);
        }
        x.set_global_alpha(1.0);
        x.set_line_width(2.6);
        for i in 0..RAYS {
            let at = i as f32 / RAYS as f32;
            let v = t.minutes.get((at * t.minutes.len() as f32) as usize).map_or(0.0, |v| v / most);
            let to = FROM + (TO - FROM) * (0.12 + 0.3 * r.next() + 0.58 * v);
            let (s, c) = (at * TAU - FRAC_PI_2).sin_cos();
            let (from, end) = ((m + c * FROM, m + s * FROM), (m + c * to, m + s * to));
            x.set_stroke(Paint::Linear { from, to: end, stops: vec![(0.0, [214, 200, 255], 0.75), (1.0, [214, 200, 255], 0.16)] });
            x.begin_path();
            x.move_to(from.0, from.1);
            x.line_to(end.0, end.1);
            x.stroke();
            if v > 0.6 || i % 11 == 0 {
                x.set_fill(Paint::Color([255; 3], 1.0));
                x.fill_rect(m + c * (to + 6.0) - 2.0, m + s * (to + 6.0) - 2.0, 4.0, 4.0);
            }
        }
        if let Some((.., texture)) = &self.turning {
            x.update_texture(texture);
        }
    }

    /// What stands in the ring: the calls a minute in a thin circle, the day's figures under it.
    fn draw_middle(&self, x: &mut Canvas, fonts: &Fonts, t: &CoreStats, num: f32) {
        let p = &self.theme;
        let y = C - RC * 0.3;
        x.set_fill(paint(p.bg, 1.0));
        x.begin_path();
        x.arc(C, C, RC * 1.1, 0.0, TAU, false);
        x.fill();
        x.set_line_width(1.6 * K);
        x.set_stroke(Paint::Color([243, 185, 138], 1.0));
        x.begin_path();
        x.arc(C, y, RC * 0.6, 0.0, TAU, false);
        x.stroke();
        x.set_text_align(Align::Center);
        x.set_text_baseline(Baseline::Alphabetic);
        let mut line = |text: &str, at: f32, size: f32, ink: Paint| {
            x.set_font(&fonts.bold, (RC * size).round());
            x.set_fill(ink);
            x.fill_text(text, C, at);
        };
        line(&format!("{num:.1}"), y + RC * 0.12, if num < 100.0 { 0.46 } else { 0.36 }, Paint::Color([141, 240, 255], 1.0));
        line(&t.tools_min, y + RC * 0.34, 0.115, paint(p.txt, 0.7));
        line(&t.calls_today, C + RC * 0.51, 0.135, Paint::Color([255; 3], 1.0));
        line(&t.ok_cache, C + RC * 0.68, 0.108, paint(p.txt2, 0.95));
    }
}

/// One strand over the ring at the angle `a`, brightest in the middle.
fn strand(x: &mut Canvas, m: f32, a: f32, turn: f32, color: Rgb8, glow: f32) {
    const STEPS: usize = 9;
    let at = |t: f32| {
        let (angle, r) = (a - FRAC_PI_2 + turn * t / PI, MID + t.sin() * HALF);
        (m + angle.cos() * r, m + angle.sin() * r)
    };
    x.set_stroke(paint8(color, 1.0));
    for j in 0..STEPS {
        let (p, q) = ((j as f32 / STEPS as f32 - 0.5) * PI, ((j + 1) as f32 / STEPS as f32 - 0.5) * PI);
        let (from, to) = (at(p), at(q));
        x.set_global_alpha(glow * (0.3 + 0.7 * ((p + q) / 2.0).cos()));
        x.begin_path();
        x.move_to(from.0, from.1);
        x.line_to(to.0, to.1);
        x.stroke();
    }
}

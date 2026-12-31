//! A new badge's reveal, as CS:GO shows an item (messages.js `showReveal`, messages.css `.tk.rv`): the screen darkens while the
//! impact's sound builds, light is pulled to the middle where only a shadow stands; on the burst the badge is there, with a
//! flash, two rings, sparks in its own colours and rays turning behind it, then its name and tier. A grand one gets more.

use crate::ease::{bezier, ease_in, ease_in_out, ease_out, frames, track};
use crate::levelup::{Badge, FADE_MS, KEY_GUARD, Takeover, impact_ms};
use crate::screen::{Running, glow, hint};
use crate::words::{Look, Pose, Shade, shine};
use crate::{Showing, rgb};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_ui::shape::upper;
use orbiterm_ui::{c, hand, lit, mix};

/// What the reveal is of: how many come after it, and whether it goes straight on from the one before (the dark is there).
pub struct Of<'a> {
    pub badge: &'a Badge,
    pub quiet: bool,
    pub left: usize,
    pub cont: bool,
    pub grand: bool,
}

/// The reveal at this moment.
struct Now {
    w: f32,
    h: f32,
    ms: f32,
    impact: f32,
    /// The time since the burst, once there was one.
    after: Option<f32>,
    /// How far the sound has built (0..1), and how far it is gone again.
    build: f32,
    out: f32,
    main: Hsla,
    soft: Hsla,
    grand: bool,
    /// The badge's side and its middle on the screen.
    side: f32,
    middle: Point<Pixels>,
    /// How the stage stands: the burst shakes it, the end lets everything grow a little.
    pose: Pose,
}

/// One of the lines under the badge.
struct Line {
    text: String,
    size: f32,
    weight: FontWeight,
    apart: f32,
    /// As much room before the first letter as after the last.
    even: bool,
    tall: f32,
    gap: f32,
    /// When it comes, from the burst.
    at: f32,
    color: Hsla,
    shades: Vec<Shade>,
}

impl Now {
    fn new(tk: &Takeover, of: &Of, screen: Size<Pixels>) -> Now {
        let (w, h) = (screen.width.as_f32(), screen.height.as_f32());
        let ms = tk.t0.elapsed().as_secs_f32() * 1000.0;
        // A key may have brought the burst forward.
        let after = tk.landed.map(|l| l.elapsed().as_secs_f32() * 1000.0);
        let impact = after.map_or((impact_ms() as f32).max(ms + 1.0), |a| ms - a);
        let out = ease_in(tk.out.map_or(0.0, |o| (o.elapsed().as_secs_f32() * 1000.0 / FADE_MS as f32).min(1.0)));
        let ((r, g, b), (r2, g2, b2)) = crate::badges().glow(&of.badge.id, of.badge.tier);
        let side = if of.grand { (h * 0.40).min(w * 0.34) } else { (h * 0.34).min(w * 0.30) };
        let middle = point(px(w / 2.0), px(0.0));
        Now { w, h, ms, impact, after, build: (ms / impact.max(1.0)).clamp(0.0, 1.0), out, main: rgb(r, g, b), soft: rgb(r2, g2, b2), grand: of.grand, side, middle, pose: Pose::default() }
    }

    /// The column of the badge and its lines, in the middle of all but the lowest 4 % of the screen.
    fn settle(&mut self, lines: &[Line]) -> f32 {
        let tall: f32 = self.side + self.h * 0.04 + lines.iter().map(|l| l.gap + l.size * l.tall).sum::<f32>();
        let top = (self.h * 0.96 - tall) / 2.0;
        self.middle.y = px(top + self.side / 2.0);
        self.pose = Pose { about: point(px(self.w / 2.0), px(self.h / 2.0)), grow: 1.0 + 0.04 * self.out, ..Pose::default() };
        if let Some(after) = self.after.filter(|a| *a < 500.0 && self.out == 0.0) {
            const SHAKE: [(f32, [f32; 3]); 7] = [(0.0, [0.0, 1.6, 0.0]), (0.15, [-1.0, -0.8, -1.2]), (0.3, [0.9, 0.6, 1.0]), (0.45, [-0.6, -0.3, 0.0]), (0.6, [0.4, 0.2, 0.0]), (0.8, [-0.15, 0.0, 0.0]), (1.0, [0.0; 3])];
            let [x, y, turn] = frames(&SHAKE, |t| bezier(0.36, 0.07, 0.19, 0.97, t), after / 500.0);
            self.pose = Pose { about: self.middle + point(self.vh(x), self.vh(y)), shift: point(self.vh(x), self.vh(y)), turn, ..Pose::default() };
        }
        top + self.side + self.h * 0.04
    }

    fn vh(&self, n: f32) -> Pixels {
        px(self.h * n / 100.0)
    }

    /// Where the badge's middle is now, and how much everything has grown.
    fn stands(&self) -> (Point<Pixels>, f32) {
        (self.pose.placed(Bounds::new(self.middle, size(px(0.0), px(0.0))), self.middle).origin, self.pose.grow)
    }
}

/// How far the gleam has crossed the badge (0..1): it crosses at 0.45 s and again at 3.2 s, 1.1 s each.
fn gleam_at(after: f32) -> Option<f32> {
    [450.0, 3200.0].into_iter().find(|at| (*at..*at + 1100.0).contains(&after)).map(|at| ease_in_out((after - at) / 1100.0))
}

/// Rays turning behind a badge, `wide` degrees of `every`, each one fading out along its length from `from` to `upto` points.
pub fn rays(window: &mut Window, mid: Point<Pixels>, (from, upto): (f32, f32), wide: f32, every: f32, turn: f32, color: Hsla) {
    let n = (360.0 / every).ceil() as usize;
    for i in 0..n {
        let deg = turn + i as f32 * every;
        // The last one ends where the first begins.
        let wide = wide.min(360.0 - i as f32 * every);
        let (a, b) = (deg.to_radians(), (deg + wide).to_radians());
        // Clockwise from the top, as CSS turns.
        let at = |angle: f32, far: f32| point(mid.x + px(angle.sin() * far), mid.y - px(angle.cos() * far));
        let mut p = PathBuilder::fill();
        p.move_to(at(a, from));
        p.line_to(at(a, upto));
        p.line_to(at(b, upto));
        p.line_to(at(b, from));
        p.close();
        if let Ok(p) = p.build() {
            window.paint_path(p, linear_gradient(deg + wide / 2.0, linear_color_stop(color, 0.0), linear_color_stop(color.opacity(0.0), 1.0)));
        }
    }
}

/// The screen's edges lit, as far in as CSS's inset shadow of this blur.
fn edges(window: &mut Window, b: Bounds<Pixels>, blur: Pixels, color: Hsla) {
    // WebKit draws a shadow a little narrower than asked, and never softer than this (measured).
    let blur = if cfg!(target_os = "macos") { (blur * 0.85).min(px(110.0)) } else { blur };
    window.paint_inset_shadows(b, Corners::default(), &[BoxShadow { inset: true, ..glow(color, blur) }]);
}

impl Now {
    /// What it says: how it came, its name, its tier, and that more were counted in at the sign-in.
    fn lines(&self, of: &Of, unit: f32) -> Vec<Line> {
        let (w, h, badge, hooks) = (self.w, self.h, of.badge, crate::badges());
        let kicker = t(if badge.id.starts_with("service-") {
            "messages.reveal.medal"
        } else if badge.tier > 1 {
            "messages.reveal.upgraded"
        } else {
            "messages.reveal.unlocked"
        });
        let tier = match badge.no {
            Some(no) => tp("messages.reveal.founder", &[("no", &no.to_string())]),
            None => hooks.tier_name(&badge.id, badge.tier, badge.tier),
        };
        let own = hand::own();
        let bright = if own { self.main } else { lit(self.main, 1.35) };
        let bold = FontWeight::EXTRA_BOLD;
        let big = (w * 0.064).min(h * 0.095);
        let mut all = vec![
            Line { text: kicker, size: (w * 0.016).min(h * 0.024), weight: bold, apart: 0.55, even: true, tall: 1.35, gap: 0.0, at: 220.0, color: self.soft, shades: vec![Shade::new(h * 0.012, self.main.opacity(0.9))] },
            Line {
                text: hooks.name(&badge.id),
                size: big,
                weight: bold,
                apart: 0.04,
                even: false,
                tall: 1.05,
                gap: h * 0.014,
                at: 340.0,
                color: if own { c("hi") } else { white() },
                shades: vec![Shade::new(big * 0.12, self.main.opacity(0.9)), Shade::new(big * 0.5, self.main.opacity(0.45)), Shade { down: big * 0.06, blur: big * 0.12, color: black() }],
            },
        ];
        if !tier.is_empty() {
            let shades = vec![Shade::new(h * 0.01, bright.opacity(0.7)), Shade { down: 2.0 * unit, blur: 4.0 * unit, color: black() }];
            all.push(Line { text: upper(&tier), size: (w * 0.022).min(h * 0.033), weight: bold, apart: 0.4, even: true, tall: 1.35, gap: h * 0.012, at: 460.0, color: bright, shades });
        }
        if of.quiet {
            all.push(Line { text: t("messages.reveal.note"), size: (w * 0.011).min(h * 0.018), weight: FontWeight::NORMAL, apart: 0.08, even: false, tall: 1.35, gap: h * 0.03, at: 700.0, color: if own { c("txt2") } else { white().opacity(0.6) }, shades: vec![] });
        }
        all
    }

    /// The lines from `top` down: each rises into its place, and goes out of focus as it all leaves.
    fn words(&self, lines: Vec<Line>, mut top: f32, unit: f32, fast: bool, r: &mut Running, window: &Window) -> Vec<Div> {
        let mut all = Vec::new();
        for (i, l) in lines.into_iter().enumerate() {
            // One at a time while it is still dark and the badge's own pictures are made: the burst's frames are as quick as the others.
            if self.after.is_none() && self.ms < 500.0 + 150.0 * i as f32 {
                break;
            }
            top += l.gap;
            let (y, tall) = (top, l.size * l.tall);
            top += tall;
            let look = || Look { family: orbiterm_ui::mono(), size: l.size, weight: l.weight, apart: l.apart, tall: l.tall, shades: l.shades, blur: 4.0 * unit, fine: 1.0 };
            let words = r.shelf.words(("reveal", i), &[(l.text, l.color)], look, l.size, window);
            let come = self.after.map_or(0.0, |after| (after - if fast { 0.0 } else { l.at }) / 450.0);
            if come <= 0.0 {
                continue;
            }
            let e = bezier(0.2, 0.9, 0.3, 1.2, come.min(1.0));
            let indent = if l.even { l.size * l.apart } else { 0.0 };
            let left = (self.w - words.size.width.as_f32() + indent) / 2.0;
            let pose = Pose { scale: 0.96 + 0.04 * e, shift: point(px(0.0), self.vh(1.6 * (1.0 - e))), ..self.words_pose() };
            all.push(div().absolute().left(px(left)).top(px(y)).opacity(e.clamp(0.0, 1.0)).child(words.view(pose)));
        }
        all
    }

    fn words_pose(&self) -> Pose {
        Pose { about: point(px(self.w / 2.0), px(self.h / 2.0)), grow: 1.0 + 0.04 * self.out, sharp: 1.0 - self.out, ..Pose::default() }
    }

    /// Behind the badge: rays, a light that grows until the burst and then breathes, two rings running out from it.
    fn behind(&self, r: &mut Running) -> Vec<AnyElement> {
        if hand::own() {
            return self.after.map(|after| self.waves(after).absolute().inset_0().size_full().into_any_element()).into_iter().collect();
        }
        let ((mid, grow), art) = (self.stands(), self.side * self.pose.grow);
        let light = r.shelf.light("glow", &[(0.0, self.soft.opacity(0.5)), (0.35, self.main.opacity(0.25)), (0.65, self.main.opacity(0.0))]);
        let (scale, strength) = match self.after {
            None => { let e = ease_in(self.build); (0.3 + 0.45 * e, 0.8 * e) }
            Some(after) if after < 300.0 => (1.0, 1.0),
            Some(after) => { let [s, o] = frames(&[(0.0, [0.95, 0.85]), (0.5, [1.06, 1.0]), (1.0, [0.95, 0.85])], ease_in_out, (after - 300.0) / 2600.0 % 1.0); (s, o) }
        };
        // Farthest-corner: the gradient's radius is the diagonal of its square of 170 %, its last colour at 65 % of that.
        let far = px(art * 0.85 * std::f32::consts::SQRT_2 * 0.65 * scale);
        let shine = shine(light, mid, size(far, far), strength).into_any_element();
        let Some(after) = self.after else { return vec![shine] };
        let (main, soft, grand, tilt, vh) = (self.main, self.soft, self.grand, self.pose.turn, self.h / 100.0 * grow);
        let turning = canvas(|_, _, _| {}, move |_, _, window, _| {
            let turn = after / 1000.0 * 360.0;
            let far = |radius: f32| (0.12 * art * radius, 0.62 * art * radius);
            let (wide, thin) = (ease_out((after / 800.0).min(1.0)), ease_out((after / 1000.0).min(1.0)));
            if grand {
                // `.rv.grand .rv-rays` is for both: the same wide rays twice, one a little shorter.
                rays(window, mid, far(1.838), 6.0, 18.0, tilt + turn / 16.0, soft.opacity(0.32 * wide));
                rays(window, mid, far(1.556), 6.0, 18.0, tilt + turn / 16.0, soft.opacity(0.32 * wide));
            } else {
                rays(window, mid, far(1.838), 5.0, 20.0, tilt + turn / 28.0, soft.opacity(0.2 * wide));
                rays(window, mid, far(1.556), 1.5, 11.0, tilt + 7.0 - turn / 40.0, main.opacity(0.22 * thin));
            }
        });
        let rings = canvas(|_, _, _| {}, move |_, _, window, _| {
            // The second one waits where it starts.
            for (p, line) in [(after / 750.0, 0.5), (((after - 120.0) / 1000.0).max(0.0), 0.25)] {
                if p >= 1.0 {
                    continue;
                }
                let e = bezier(0.1, 0.6, 0.3, 1.0, p);
                let (grow, fade) = (0.6 + 2.8 * e, 1.0 - e);
                let r = px(art / 2.0 * grow);
                let ring = Bounds::new(point(mid.x - r, mid.y - r), size(r * 2.0, r * 2.0));
                let blur = px(vh * 3.0 * grow);
                window.paint_box_shadows(ring, Corners::all(r), &[glow(main.opacity(0.8 * fade), blur)]);
                window.paint_inset_shadows(ring, Corners::all(r), &[BoxShadow { inset: true, ..glow(main.opacity(0.6 * fade), blur) }]);
                window.paint_quad(quad(ring, r, transparent_black(), px(vh * line * grow), soft.opacity(0.9 * fade), BorderStyle::default()));
            }
        });
        vec![turning.absolute().inset_0().size_full().into_any_element(), shine, rings.absolute().inset_0().size_full().into_any_element()]
    }

    /// The two rings alone, plain lines.
    fn waves(&self, after: f32) -> Canvas<()> {
        let ((mid, _), art, soft) = (self.stands(), self.side * self.pose.grow, self.soft);
        canvas(|_, _, _| {}, move |_, _, window, _| {
            for (p, line) in [(after / 750.0, 2.0), (((after - 120.0) / 1000.0).max(0.0), 1.0)].into_iter().filter(|(p, _)| *p < 1.0) {
                let e = bezier(0.1, 0.6, 0.3, 1.0, p);
                let r = px(art / 2.0 * (0.6 + 2.8 * e));
                let ring = Bounds::new(point(mid.x - r, mid.y - r), size(r * 2.0, r * 2.0));
                window.paint_quad(quad(ring, px(0.0), transparent_black(), px(line), soft.opacity(0.9 * (1.0 - e)), BorderStyle::default()));
            }
        })
    }

    /// The badge: only its shadow while the sound builds, trembling at the end; itself on the burst, slamming in; then it floats.
    fn art(&self, badge: &Badge) -> Div {
        let mut now = Showing { side: px(self.side), vh: self.vh(1.0), pose: self.pose, dark: self.after.is_none(), bright: 1.0, flare: 0.0, gleam: None };
        let mut strength = 1.0;
        match self.after {
            None => {
                let ease = |t: f32| bezier(0.3, 0.0, 0.7, 1.0, t);
                strength = track(&[(0.0, 0.0), (0.35, 0.85), (1.0, 1.0)], ease, self.build);
                let [scale, x] = frames(&[(0.0, [0.72, 0.0]), (0.86, [0.94, 0.0]), (0.9, [0.93, -0.35]), (0.94, [0.95, 0.35]), (0.97, [0.94, -0.2]), (1.0, [0.96, 0.0])], ease, self.build);
                (now.pose.scale, now.pose.shift.x) = (scale, self.vh(x) * scale);
            }
            // In four steps, and there it stays.
            Some(after) if hand::own() => {
                let come = (after / 75.0).floor().clamp(0.0, 4.0) / 4.0;
                (now.pose.scale, strength) = (1.2 - 0.2 * come, 0.4 + 0.6 * come);
            }
            Some(after) => {
                let ease = |t: f32| bezier(0.2, 0.9, 0.3, 1.3, t);
                [now.pose.scale, now.bright, now.flare] = frames(&[(0.0, [1.22, 2.6, 1.0]), (0.45, [0.94, 1.3, 0.0]), (1.0, [1.0, 1.0, 0.0])], ease, after / 600.0);
                if after > 600.0 {
                    now.pose.shift.y -= self.vh(track(&[(0.0, 0.0), (0.5, 1.2), (1.0, 0.0)], ease_in_out, (after - 600.0) / 4500.0 % 1.0));
                }
                now.gleam = gleam_at(after);
            }
        }
        let half = px(self.side / 2.0);
        div().absolute().left(self.middle.x - half).top(self.middle.y - half).size(px(self.side)).opacity(strength).child(crate::badges().show(&badge.id, badge.tier, now))
    }

    /// The light along the screen's edges, a frame's corners closing in on it, and a line of light along its top and bottom.
    fn frame(&self) -> Canvas<()> {
        if hand::own() {
            return self.corners();
        }
        let (main, soft, build, after, h) = (self.main, self.soft, self.build, self.after, self.h);
        canvas(|_, _, _| {}, move |b, _, window, _| {
            let v = |n: f32| px(h * n / 100.0);
            // The burst's own light goes over into the one that stays.
            let settled = ease_out((after.unwrap_or(900.0) / 900.0).min(1.0));
            let k = match after {
                None => track(&[(0.0, 0.0), (0.45, 0.35), (0.55, 0.15), (0.7, 0.5), (0.78, 0.25), (0.88, 0.7), (0.93, 0.4), (1.0, 0.9)], ease_in, build),
                Some(after) if after < 900.0 => 1.0 - 0.25 * settled,
                Some(after) => track(&[(0.0, 0.75), (0.5, 0.4), (1.0, 0.75)], ease_in_out, (after - 900.0) / 2600.0 % 1.0),
            };
            let far = mix(soft.opacity(0.95), main.opacity(0.6), settled);
            let near = mix(white().opacity(0.9), soft.opacity(0.55), settled);
            edges(window, b, v(5.0 - 2.5 * settled), near.opacity(k));
            edges(window, b, v(26.0 - 12.0 * settled), far.opacity(k));
            let (aside, shown) = match after {
                None => { let ease = |t: f32| bezier(0.2, 0.8, 0.2, 1.0, t); (v(8.0) * (1.0 - ease(build)), track(&[(0.0, 0.0), (0.5, 0.9), (1.0, 1.0)], ease, build)) }
                Some(_) => (px(0.0), 1.0),
            };
            let slam = after.map_or(1.0, |after| bezier(0.2, 0.9, 0.3, 1.3, (after / 600.0).min(1.0)));
            let (long, thick) = (v(8.0) * (1.6 - 0.6 * slam), v(0.5) * (1.6 - 0.6 * slam));
            // brightness(2.2) drop-shadow(...) to drop-shadow(...): nothing between them, so they change places halfway.
            let (line, light, blur) = if after.is_some() && slam < 0.5 { (lit(soft, 2.2), soft, v(4.0)) } else { (soft, main.opacity(0.95), v(2.0)) };
            let f = b.dilate(-v(2.4) + aside);
            for (x, y, sx, sy) in [(f.left(), f.top(), 1.0, 1.0), (f.right(), f.top(), -1.0, 1.0), (f.left(), f.bottom(), 1.0, -1.0), (f.right(), f.bottom(), -1.0, -1.0)] {
                let bar = |w: Pixels, h: Pixels| Bounds::from_corners(point(x.min(x + w * sx), y.min(y + h * sy)), point(x.max(x + w * sx), y.max(y + h * sy)));
                let parts = [bar(long, thick), bar(thick, long)];
                for part in parts {
                    window.paint_drop_shadows(part, Corners::default(), &[glow(light.opacity(shown), blur)]);
                }
                for part in parts {
                    window.paint_quad(fill(part, line.opacity(shown)));
                }
            }
            let Some(after) = after else { return };
            let [wide, k] = frames(&[(0.0, [0.0, 1.0]), (0.35, [1.0, 1.0]), (1.0, [1.0, 0.3])], ease_out, after / 1300.0);
            let half = (f.size.width / 2.0 - v(9.0)) * wide;
            let (clear, full, mid) = (soft.opacity(0.0), soft.opacity(k), f.center().x);
            for y in [f.top() + v(0.1), f.bottom() - v(0.4)] {
                let whole = Bounds::new(point(mid - half, y), size(half * 2.0, v(0.3)));
                window.paint_box_shadows(whole, Corners::default(), &[glow(main.opacity(0.9 * k), v(1.5))]);
                window.paint_quad(fill(Bounds::new(whole.origin, size(half, v(0.3))), linear_gradient(90.0, linear_color_stop(clear, 0.0), linear_color_stop(full, 1.0))));
                window.paint_quad(fill(Bounds::new(point(mid, y), size(half, v(0.3))), linear_gradient(90.0, linear_color_stop(full, 0.0), linear_color_stop(clear, 1.0))));
            }
        })
    }

    /// Four corners in double lines closing in on it.
    fn corners(&self) -> Canvas<()> {
        let (soft, build, after, h) = (self.soft, self.build, self.after, self.h);
        canvas(|_, _, _| {}, move |b, _, window, _| {
            let v = |n: f32| px((h * n / 100.0).round());
            let ease = |t: f32| bezier(0.2, 0.8, 0.2, 1.0, t);
            let (aside, shown) = if after.is_some() { (px(0.0), 1.0) } else { (v(8.0) * (1.0 - ease(build)), track(&[(0.0, 0.0), (0.5, 0.9), (1.0, 1.0)], ease, build)) };
            let (f, long, thin) = (b.dilate(-v(2.4) + aside), v(8.0), px(2.0));
            for (x, y, sx, sy) in [(f.left(), f.top(), 1.0, 1.0), (f.right(), f.top(), -1.0, 1.0), (f.left(), f.bottom(), 1.0, -1.0), (f.right(), f.bottom(), -1.0, -1.0)] {
                for inn in [px(0.0), px(4.0)] {
                    let (x, y, long) = (x + inn * sx, y + inn * sy, long - inn);
                    let bar = |w: Pixels, h: Pixels| Bounds::from_corners(point(x.min(x + w * sx), y.min(y + h * sy)), point(x.max(x + w * sx), y.max(y + h * sy)));
                    window.paint_quad(fill(bar(long, thin), soft.opacity(shown)));
                    window.paint_quad(fill(bar(thin, long), soft.opacity(shown)));
                }
            }
        })
    }

    /// The sparks, which go on from where the last frame left them.
    fn sparks(&self, r: &Running) -> Canvas<()> {
        let (sparks, mid) = (r.sparks.clone(), self.stands().0);
        let (ms, impact, grand, half, short, main, soft) = (self.ms, self.impact, self.grand, self.side / 2.0, self.w.min(self.h), self.main, self.soft);
        canvas(|_, _, _| {}, move |b, _, window, _| {
            let mut sparks = sparks.borrow_mut();
            sparks.go(ms, impact, grand, (mid.x.as_f32(), mid.y.as_f32()), half, short);
            sparks.paint(b.origin, main, soft, window);
        })
    }
}

pub fn view(tk: &Takeover, of: &Of, r: &mut Running, screen: Size<Pixels>, window: &Window) -> AnyElement {
    let unit = crate::u(1.0).to_pixels(window.rem_size()).as_f32();
    let mut now = Now::new(tk, of, screen);
    let lines = now.lines(of, unit);
    let top = now.settle(&lines);
    let (w, h) = (now.w, now.h);

    // Farthest-corner circles: their radius reaches the corner of the screen farthest from their middle.
    let reach = |down: f32, last: f32| { let far = px((w / 2.0).hypot(h * (1.0 - down).max(down)) * last); size(far, far) };
    let dark = if now.after.is_some() || of.cont { 1.0 } else { bezier(0.4, 0.0, 0.8, 1.0, now.build) };
    let (deep, last) = if of.grand { (0.42, 0.60) } else { (0.28, 0.55) };
    let light = r.shelf.light("veil", &[(0.0, now.main.opacity(deep)), (last, now.main.opacity(0.0))]);
    let own = hand::own();
    let veil = div().absolute().inset_0().opacity(dark).bg(if own { c("bg").opacity(0.96) } else { rgb(6, 6, 9).opacity(0.9) }).when(!own, |d| d.child(shine(light, point(px(w / 2.0), px(h * 0.42)), reach(0.42, last), 1.0)));
    let flash = r.shelf.light("flash", &[(0.0, white().opacity(0.85)), (0.12, now.soft.opacity(0.45)), (0.30, now.main.opacity(0.12)), (0.55, now.main.opacity(0.0))]);
    let flash = now.after.filter(|a| *a < 400.0 && !own).map(|after| shine(flash, point(px(w / 2.0), px(h * 0.40)), reach(0.40, 0.55), track(&[(0.0, 0.0), (0.1, 0.8), (1.0, 0.0)], ease_out, after / 400.0)));

    let next = if of.left > 0 { tp("messages.reveal.next", &[("left", &of.left.to_string())]) } else { t("messages.takeover.hint") };
    let hint = tk.free.then(|| hint(next, if own { c("txt3") } else { now.soft.opacity(0.8) }, now.after.unwrap_or(0.0) - KEY_GUARD as f32, screen, r, window));
    div()
        .absolute()
        .inset_0()
        .opacity(1.0 - now.out)
        .child(veil)
        .children(now.behind(r))
        .child(now.art(of.badge))
        .children(now.words(lines, top, unit, tk.fast, r, window))
        .child(now.frame().absolute().inset_0().size_full())
        .child(now.sparks(r).absolute().inset_0().size_full())
        .children(flash)
        .children(hint)
        .into_any_element()
}

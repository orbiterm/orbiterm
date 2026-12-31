//! The level-up and rank-up takeover (messages.js `showTakeover`, messages.css `#takeover`): the screen is hacked for a few
//! seconds. A log is typed, the title settles out of noise and lands, confetti falls, and it glitches away again.

use crate::ease::{bezier, ease_out, frames, stairs, track};
use crate::levelup::{DECRYPT_MS, LAND_MS, OUT_MS, Takeover, lock_ms};
use crate::screen::{Running, hint, rnd};
use crate::words::{Look, Pose, Shade, Words, lay, shine, wrapped};
use crate::{hex, rgb};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_cloud::xp;
use orbiterm_ui::{c, hand};
use orbiterm_ui::shape::upper;
use orbiterm_ui::tagged::{Tone, pieces, plain};
use std::rc::Rc;
use std::sync::Arc;

const GLYPHS: &[u8] = b"!<>-_\\/[]{}=+*^?#$%&@01ABCDEFXZ";
/// The title's first noise, and the first piece of confetti.
const TITLE_MS: f32 = 260.0;
const CONFETTI_MS: f32 = 900.0;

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
        let all = format!("{}{}{}{}", self.word, self.sub.iter().map(|s| s.0.as_str()).collect::<String>(), self.last, self.log.concat());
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
        sub: if rank_up { pieces(&t("messages.takeover.now"), &[("article", article), ("rank", &is)]) } else { pieces(&t("messages.takeover.level"), &[("level", &level)]) },
        last: if rank_up { plain(&t("messages.takeover.lv"), &[("level", &level)]) } else { is },
    }
}

/// The takeover at this moment.
struct Now {
    w: f32,
    h: f32,
    /// A page's px at the app's text size.
    unit: f32,
    ms: f32,
    /// Since the title landed.
    since: f32,
    rank: Hsla,
    /// The picture breaks up until the title lands, and once more halfway through.
    glitch: bool,
    /// How everything stands: a glitch throws it aside and lets it lean, and so does its end.
    pose: Pose,
    shown: f32,
}

impl Now {
    fn new(tk: &Takeover, to: i64, read_ms: u64, screen: Size<Pixels>, unit: f32) -> Now {
        let (w, h) = (screen.width.as_f32(), screen.height.as_f32());
        let ms = tk.t0.elapsed().as_secs_f32() * 1000.0;
        let since = ms - LAND_MS as f32;
        let half = read_ms as f32 / 2.0;
        let shock = (half..half + 130.0).contains(&since);
        let glitch = since < 0.0 || shock;
        let (r, g, b) = xp::rank(to).color;
        // tk-shift, from the moment the glitch began.
        const SHIFT: [(f32, [f32; 3]); 5] = [(0.0, [0.0; 3]), (0.25, [-1.6, 0.4, -9.0]), (0.5, [1.1, -0.3, 0.0]), (0.75, [-0.5, 0.0, 6.0]), (1.0, [0.0; 3])];
        let began = if shock { since - half } else { ms };
        let [mut x, mut y, mut lean] = if glitch { frames(&SHIFT, stairs(4.0), began / 240.0 % 1.0) } else { [0.0; 3] };
        let mut shown = 1.0;
        if let Some(out) = tk.out {
            let p = (out.elapsed().as_secs_f32() * 1000.0 / OUT_MS as f32).min(1.0);
            [shown, x, lean] = frames(&[(0.0, [1.0, 0.0, 0.0]), (0.25, [0.6, -2.0, 10.0]), (0.5, [0.85, 1.2, 0.0]), (0.75, [0.3, 0.0, -6.0]), (1.0, [0.0, 0.0, 0.0])], stairs(6.0), p);
            y = 0.0;
        }
        let shift = point(px(w * x / 100.0), px(h * y / 100.0));
        let pose = Pose { about: point(px(w / 2.0), px(h / 2.0)) + shift, lean, shift, ..Pose::default() };
        Now { w, h, unit, ms, since, rank: rgb(r, g, b), glitch, pose, shown }
    }

    /// A line in the middle of the screen, `y` from its top, rising into its place from `at` on.
    fn risen(&self, words: Rc<Words>, y: f32, at: f32) -> Option<Div> {
        let come = ((self.since - at) / 400.0).clamp(0.0, 1.0);
        let e = ease_out(come);
        let pose = Pose { shift: self.pose.shift + point(px(0.0), px(self.h * 0.012 * (1.0 - e))), ..self.pose };
        (come > 0.0).then(|| self.centred(&words, y).opacity(e).child(words.view(pose)))
    }

    /// The room of a line in the middle of the screen.
    fn centred(&self, words: &Words, y: f32) -> Div {
        div().absolute().left(px((self.w - words.size.width.as_f32()) / 2.0)).top(px(y))
    }

    /// The breach, a line at a time, with a block at its end.
    fn log(&self, l: &Lines, r: &mut Running, window: &Window) -> Div {
        let size = (self.w * 0.01).clamp(11.0 * self.unit, 16.0 * self.unit);
        let typed = ((((self.ms - 90.0) / 120.0).floor() + 1.0).max(0.0) as usize).min(l.log.len());
        let mut all = div();
        for (i, line) in l.log.iter().take(typed).enumerate() {
            let (color, light) = if i == 0 { (c("red"), Shade::new(10.0 * self.unit, c("red").opacity(0.85))) } else { (self.rank, Shade::new(8.0 * self.unit, self.rank.opacity(0.7))) };
            let look = || Look { family: orbiterm_ui::mono(), size, weight: FontWeight::BOLD, apart: 0.06, tall: 1.65, shades: vec![light], blur: 0.0, fine: 1.0 };
            let words = r.shelf.words(("log", i), &[(line.clone(), color)], look, size, window);
            let pose = Pose { lean: if self.shown < 1.0 { self.pose.lean } else { 0.0 }, shift: if self.shown < 1.0 { self.pose.shift } else { Point::default() }, ..self.pose };
            let (left, top) = (px(self.w * 0.03) + pose.shift.x, px(self.h * 0.04 + i as f32 * size * 1.65));
            // The block blinks from the moment its line was typed.
            let lit = i + 1 == typed && ((self.ms - 90.0 - i as f32 * 120.0) / 250.0) as i64 % 2 == 0;
            let block = lit.then(|| div().absolute().left(left + words.size.width + px(size * 0.2)).top(top + px(size * 0.31)).w(px(size * 0.6)).h(px(size * 1.05)).bg(self.rank));
            all = all.child(div().absolute().left(left - pose.shift.x).top(top).child(words.view(pose))).children(block);
        }
        all
    }

    /// The title: its letters settle from random ones, then it lands; two slices of it in other colours run over it.
    fn title(&self, tk: &Takeover, l: &Lines, size: f32, y: f32, r: &mut Running, window: &Window) -> Option<Div> {
        if self.ms < TITLE_MS {
            return None;
        }
        let letters: Vec<char> = l.word.chars().collect();
        let (from, land) = (DECRYPT_MS as f32, LAND_MS as f32);
        let settled = (((self.ms - from) / (land - from)).clamp(0.0, 1.0) * letters.len() as f32) as usize;
        let turn = (self.ms / 40.0) as u64;
        let noise = |i: usize| GLYPHS[(rnd(tk.seed, i as u64, turn) * GLYPHS.len() as f32) as usize % GLYPHS.len()] as char;
        let word: String = letters.iter().enumerate().map(|(i, ch)| if i < settled || *ch == ' ' { *ch } else { noise(i) }).collect();

        let shades = vec![Shade::new(size * 0.1, self.rank.opacity(0.95)), Shade::new(size * 0.45, self.rank.opacity(0.55))];
        let blur = if self.since >= 0.0 { 6.0 * self.unit } else { 0.0 };
        let look = |shades: Vec<Shade>, blur: f32, fine: f32| Look { family: orbiterm_ui::mono(), size, weight: FontWeight::EXTRA_BOLD, apart: 0.04, tall: 1.0, shades, blur, fine };
        let whole = r.shelf.words(("title", (blur > 0.0) as usize), &[(word.clone(), if hand::own() { c("hi") } else { white() })], || look(shades, blur, 1.0), size, window);
        // The slices blend "screen" with the light round the title.
        let lit = |color: Hsla| {
            let (a, b) = (Rgba::from(color), Rgba::from(self.rank.opacity(0.4)));
            let one = |a: f32, light: f32| 1.0 - (1.0 - a) * (1.0 - light * b.a);
            Hsla::from(Rgba { r: one(a.r, b.r), g: one(a.g, b.g), b: one(a.b, b.b), a: 1.0 })
        };
        let first = r.shelf.words(("slice", 0), &[(word.clone(), lit(c("amber")))], || look(vec![], 0.0, 0.5), size, window);
        let second = r.shelf.words(("slice", 1), &[(word, lit(c("red")))], || look(vec![], 0.0, 0.5), size, window);

        let landed = self.since >= 0.0;
        // In four steps where all is typed.
        let come = if hand::own() { (self.since / 75.0).floor().clamp(0.0, 4.0) / 4.0 } else { bezier(0.2, 0.9, 0.3, 1.3, (self.since / 350.0).clamp(0.0, 1.0)) };
        let far = hand::either(0.25, 0.2);
        let pose = if landed { Pose { scale: 1.0 + far - far * come, sharp: come.clamp(0.0, 1.0), ..self.pose } } else { self.pose };
        let up = frames(&[(0.0, [0.0, 85.0]), (0.2, [30.0, 42.0]), (0.4, [72.0, 4.0]), (0.6, [8.0, 62.0]), (0.8, [46.0, 28.0]), (1.0, [0.0, 85.0])], stairs(5.0), self.ms / 700.0 % 1.0);
        let low = frames(&[(0.0, [60.0, 12.0]), (0.25, [14.0, 70.0]), (0.5, [82.0, 2.0]), (0.75, [36.0, 40.0]), (1.0, [60.0, 12.0])], stairs(4.0), self.ms / 550.0 % 1.0);
        let slice = |words: &Rc<Words>, [top, bottom]: [f32; 2], aside: f32| {
            let pose = Pose { shift: pose.shift + point(px(size * aside * pose.scale), px(0.0)), ..pose };
            words.slice(pose, top / 100.0, 1.0 - bottom / 100.0).opacity(0.85 * if landed { 0.55 * come.clamp(0.0, 1.0).powi(2) } else { 1.0 })
        };
        // On the white letters that shows nothing: here they lie under them, and come only as these grow solid.
        let drawn = whole.room().child(whole.lights(pose)).child(slice(&first, up, -0.035)).child(slice(&second, low, 0.035)).child(whole.letters(pose));
        Some(self.centred(&whole, y).opacity(if landed { (0.4 + 0.6 * come).min(1.0) } else { 1.0 }).child(drawn))
    }

    /// A new rank's headband: it drops onto the title and settles.
    fn band(&self, image: Arc<RenderImage>, wide: f32, y: f32, r: &mut Running) -> Option<Div> {
        let light = r.shelf.halo(&image, wide, 10.0 * self.unit, self.rank.opacity(0.45));
        (self.since >= 0.0).then(|| {
            let e = bezier(0.2, 1.4, 0.45, 1.0, (self.since / 700.0).min(1.0));
            let left = 1.0 - e;
            let rest = Bounds::new(point(px((self.w - wide) / 2.0), px(y)), size(px(wide), px(wide * 0.4)));
            let shift = self.pose.shift - point(px(0.0), px(self.h * 0.07 * left));
            let turn = -6.0 * left;
            let about = if turn.abs() > 0.01 { rest.center() + shift } else { self.pose.about };
            let pose = Pose { scale: 1.0 + 0.5 * left, turn: if turn.abs() > 0.01 { turn } else { 0.0 }, about, shift, ..self.pose };
            let drawn = canvas(|_, _, _| {}, move |_, _, window, _| {
                if let Some((light, round)) = light {
                    lay(window, &light, round + rest.origin, rest.center(), &pose, None, true);
                }
                lay(window, &image, rest, rest.center(), &pose, None, false);
            });
            div().absolute().inset_0().opacity(e.clamp(0.0, 1.0)).child(drawn.size_full())
        })
    }

    /// Bars of colour across the screen while the picture breaks up.
    fn bars(&self, seed: u64) -> Canvas<()> {
        let (ms, rank, breaking) = (self.ms, self.rank, self.glitch || self.shown < 1.0);
        canvas(|_, _, _| {}, move |b, _, window, _| {
            if !breaking {
                return;
            }
            // tk-bar: there in .16 s, in three steps, and back.
            let p = ms / 160.0 % 2.0;
            let sway = -0.04 + 0.08 * stairs(3.0)(if p < 1.0 { p } else { 2.0 - p });
            for i in 0..14u64 {
                let color = if rnd(seed, i, 1) < 0.4 { rank } else { [hex(0xf88008), hex(0xffb057), hex(0xffd23f), hex(0xff4d4d), white()][(rnd(seed, i, 2) * 5.0) as usize % 5] };
                let place = point(b.left() + b.size.width * (rnd(seed, i, 3) * 0.7 - 0.1 + sway), b.top() + b.size.height * rnd(seed, i, 4));
                window.paint_quad(fill(Bounds::new(place, size(b.size.width * (0.3 + 0.8 * rnd(seed, i, 5)), b.size.height * (0.003 + 0.05 * rnd(seed, i, 6)))), color.opacity(0.55)));
            }
        })
    }

    /// The dark that comes flickering, with the rank's light in it, and the grain over it.
    fn ground(&self, noise: Arc<RenderImage>, r: &mut Running) -> Div {
        let veil = track(&[(0.0, 0.0), (0.2, 0.9), (0.4, 0.25), (0.6, 1.0), (0.8, 0.55), (1.0, 1.0)], stairs(6.0), self.ms / 500.0);
        if hand::own() {
            return div().absolute().inset_0().opacity(veil).bg(c("bg").opacity(0.94));
        }
        let light = r.shelf.light("veil", &[(0.0, self.rank.opacity(0.2)), (0.62, self.rank.opacity(0.0))]);
        // Farthest-corner: an ellipse as wide and high as its farthest sides, times the root of two.
        let far = |side: f32| px(side * std::f32::consts::SQRT_2 * 0.62);
        let light = shine(light, point(px(self.w / 2.0), px(self.h * 0.46)), size(far(self.w / 2.0), far(self.h * 0.54)), 1.0);
        // tk-noise: its picture is as large as the screen and 40 % more on each side.
        const DRIFT: [(f32, [f32; 2]); 6] = [(0.0, [0.0, 0.0]), (0.2, [-6.0, 4.0]), (0.4, [5.0, -3.0]), (0.6, [-3.0, -6.0]), (0.8, [6.0, 5.0]), (1.0, [0.0, 0.0])];
        let [dx, dy] = frames(&DRIFT, stairs(6.0), self.ms / 450.0 % 1.0);
        let grain = canvas(|_, _, _| {}, move |b, _, window, _| {
            // On whole points, where its pixels are the screen's.
            let first = |side: Pixels, by: f32| (side.as_f32() * (by / 100.0 * 1.8 - 0.4)).round().rem_euclid(220.0) - 220.0;
            let mut y = first(b.size.height, dy);
            while y < b.size.height.as_f32() {
                let mut x = first(b.size.width, dx);
                while x < b.size.width.as_f32() {
                    let tile = Bounds::new(b.origin + point(px(x), px(y)), size(px(220.0), px(220.0)));
                    let _ = window.paint_image(tile, tile, Corners::default(), noise.clone(), 0, false);
                    x += 220.0;
                }
                y += 220.0;
            }
        });
        div()
            .absolute()
            .inset_0()
            .child(div().absolute().inset_0().opacity(veil).bg(c("deep").opacity(0.84)).child(light))
            .child(div().absolute().inset_0().opacity(if self.glitch { 0.3 } else { 0.08 }).child(grain.size_full()))
    }

    fn confetti(&self, r: &Running) -> Canvas<()> {
        let (ms, confetti) = (self.ms, r.confetti.clone());
        let colors = [self.rank, self.rank, c("accent"), c("accent-soft"), c("amber"), white(), c("red")];
        canvas(|_, _, _| {}, move |b, _, window, _| {
            if ms >= CONFETTI_MS {
                let mut confetti = confetti.borrow_mut();
                confetti.go(ms - CONFETTI_MS, b.size.width.as_f32(), b.size.height.as_f32());
                if !confetti.over() {
                    confetti.paint(b.origin, &colors, window);
                }
            }
        })
    }

    /// The band, the title and the two lines under it, one column in the middle of the screen.
    fn center(&self, tk: &Takeover, l: &Lines, r: &mut Running, window: &Window) -> Vec<Div> {
        let (w, h, bold) = (self.w, self.h, FontWeight::EXTRA_BOLD);
        let (s2, s3) = ((w * 0.03).min(h * 0.044), (w * 0.014).min(h * 0.022));
        let runs: Vec<(String, Hsla)> = l.sub.iter().map(|(text, tone)| (text.clone(), if *tone == Tone::Bold { self.rank } else { c("hi") })).collect();
        let shades = || vec![Shade::new(14.0 * self.unit, self.rank.opacity(0.7)), Shade { down: 2.0 * self.unit, blur: 6.0 * self.unit, color: black() }];
        let rows: Vec<Rc<Words>> = wrapped(&runs, s2, bold, 0.3, w * 0.92, window)
            .into_iter()
            .enumerate()
            .map(|(i, row)| r.shelf.words(("sub", i), &row, || Look { family: orbiterm_ui::mono(), size: s2, weight: bold, apart: 0.3, tall: 1.35, shades: shades(), blur: 0.0, fine: 1.0 }, s2, window))
            .collect();
        let look = || Look { family: orbiterm_ui::mono(), size: s3, weight: FontWeight::BOLD, apart: 0.5, tall: 1.35, shades: vec![Shade { down: self.unit, blur: 4.0 * self.unit, color: black() }], blur: 0.0, fine: 1.0 };
        let last = r.shelf.words(("last", 0), &[(l.last.clone(), self.rank.opacity(0.9))], look, s3, window);

        let big = (w * 0.15).min(h * 0.24).min(w * 1.2 / l.word.chars().count().max(1) as f32);
        let wide = (w * 0.24).min(340.0 * self.unit);
        let band = r.band.clone();
        let head = if band.is_some() { wide * 0.4 + h * 0.025 } else { 0.0 };
        let tall = head + big + h * 0.02 + rows.len() as f32 * s2 * 1.35 + h * 0.012 + s3 * 1.35;
        let top = (h - tall) / 2.0;
        let mut all: Vec<Div> = band.and_then(|band| self.band(band, wide, top, r)).into_iter().chain(self.title(tk, l, big, top + head, r, window)).collect();
        let mut y = top + head + big + h * 0.02;
        for row in rows {
            all.extend(self.risen(row, y, 160.0));
            y += s2 * 1.35;
        }
        all.extend(self.risen(last, y + h * 0.012, 300.0));
        all
    }
}

pub fn view(tk: &Takeover, to: i64, rank_up: bool, read_ms: u64, l: Lines, noise: Arc<RenderImage>, r: &mut Running, screen: Size<Pixels>, window: &Window) -> AnyElement {
    let now = Now::new(tk, to, read_ms, screen, crate::u(1.0).to_pixels(window.rem_size()).as_f32());
    let scan = canvas(|_, _, _| {}, |b, _, window, _| {
        let mut y = b.bottom() - px(1.0);
        while y > b.top() - px(1.0) {
            window.paint_quad(fill(Bounds::new(point(b.left(), y), size(b.size.width, px(1.0))), black().opacity(0.3)));
            y -= px(3.0);
        }
    });
    let hint = tk.free.then(|| hint(t("messages.takeover.hint"), if hand::own() { c("txt3") } else { now.rank.opacity(0.85) }, now.ms - lock_ms(rank_up) as f32, screen, r, window));
    // What lies flat goes aside as a whole when it leaves; what stands leans too, by its own pose.
    let aside = if now.shown < 1.0 { now.pose.shift.x } else { px(0.0) };
    let flat = div().absolute().inset_0().left(aside).child(now.ground(noise, r)).child(now.confetti(r).absolute().inset_0().size_full()).child(now.bars(tk.seed).absolute().inset_0().size_full());
    div()
        .absolute()
        .inset_0()
        .opacity(now.shown)
        .child(flat)
        .child(now.log(&l, r, window))
        .children(now.center(tk, &l, r, window))
        .children(hint)
        .when(!hand::own(), |d| d.child(scan.absolute().inset_0().size_full()))
        .into_any_element()
}

//! The spaceship attack on the screen: the show (the ship, its shots, the cockpit's frame, the glass that cracks and seals) as a
//! film of the original 3D scene, and over it the strips: LOCKED ON, LOCK LOST, DANGER, and the plate of your own hit (attack.css).
//! Every click passes through the window it is in. With reduced motion there is no ship: two still pictures fade in and out.
//!
//! `assets/show.bin` was made from the original scene (attack3d/scene3d.js), drawn without its noise at 1600x960 and 30 frames a
//! second from -1600 ms on the show's clock: "OSHW", then width, height, tile, rate and count as u16; for each frame the box of
//! 64 px tiles that changed (x, y, w, h in tiles, a u32 length; w 0: nothing changed), a bit for each of its tiles, and a WebP of
//! the box with the colour times its opacity, and under it the opacity as grey.

use crate::attack::{BANNER_MS, HIT_PLATE_MS, LOST_MS, STRIP_MS, Stage, t_ms};
use crate::model::Moments;
use crate::screen::{along, bars, glow};
use crate::{hex, rgb, sans};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_ui::pictures;
use orbiterm_ui::shape::spaced;
use orbiterm_ui_messages::data::{Tone, plain, rich};
use orbiterm_ui_messages::parts::admin_mark;
use smallvec::SmallVec;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

const FILM: &[u8] = include_bytes!("../assets/show.bin");
const FRAME: &[u8] = include_bytes!("../assets/calm-frame.webp");
const CRACKS: &[u8] = include_bytes!("../assets/calm-cracks.webp");
const RETICLE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"><path d="M3 8V3h5M16 3h5v5M21 16v5h-5M8 21H3v-5"/><circle cx="12" cy="12" r="1.6" fill="black" stroke="none"/></svg>"#;
/// The strips leave in this long.
const LEAVE_MS: f32 = 380.0;
const HOT: u32 = 0xff6a1a;
const AMBER: u32 = 0xffb020;
const CREAM: u32 = 0xfff1de;

/// This many frames are worked out at once, so a busy computer keeps up too.
const AHEAD: usize = 3;

/// One frame that changes something: when it is due, the box of tiles it is about, which of them it has, and their picture.
struct Piece {
    at: f32,
    area: [usize; 4],
    marks: &'static [u8],
    webp: &'static [u8],
}

fn head(i: usize) -> usize {
    u16::from_le_bytes([FILM[4 + i * 2], FILM[5 + i * 2]]) as usize
}

/// The film's frames in order.
fn film() -> impl Iterator<Item = Piece> {
    let (rate, count) = (head(3) as f32, head(4));
    let mut at = 14;
    (0..count).filter_map(move |n| {
        let h = &FILM[at..at + 8];
        let area = [h[0], h[1], h[2], h[3]].map(usize::from);
        let marks = &FILM[at + 8..][..(area[2] * area[3]).div_ceil(8)];
        let webp = &FILM[at + 8 + marks.len()..][..u32::from_le_bytes([h[4], h[5], h[6], h[7]]) as usize];
        at += 8 + marks.len() + webp.len();
        (area[2] > 0).then_some(Piece { at: t_ms::LOCK_START + n as f32 * 1000.0 / rate, area, marks, webp })
    })
}

impl Piece {
    /// Every line of the tiles it has: where in the box (a tile's column and the line), for each.
    fn lines(&self, tile: usize) -> impl Iterator<Item = (usize, usize)> + '_ {
        let [_, _, w, h] = self.area;
        (0..w * h).filter(|i| self.marks[i / 8] & (128 >> (i % 8)) != 0).flat_map(move |i| (0..tile).map(move |r| (i % w * tile, i / w * tile + r)))
    }

    /// The box as the window draws it: blue first, the colour not multiplied by its opacity.
    fn unpack(&self) -> Vec<u8> {
        let tile = head(2);
        let (wide, high) = (self.area[2] * tile, self.area[3] * tile);
        let mut out = vec![0; wide * high * 4];
        let Ok(picture) = image::load_from_memory_with_format(self.webp, image::ImageFormat::WebP) else { return out };
        let picture = picture.into_rgb8().into_raw();
        let half = wide * high * 3;
        for (x, y) in self.lines(tile) {
            let from = (y * wide + x) * 3;
            let (color, opacity) = (&picture[from..from + tile * 3], &picture[half + from..half + from + tile * 3]);
            let to = (y * wide + x) * 4;
            for ((out, c), a) in out[to..to + tile * 4].chunks_exact_mut(4).zip(color.chunks_exact(3)).zip(opacity.chunks_exact(3)) {
                let a = a[1] as u32;
                if a >= 3 {
                    let full = (255 << 16) / a;
                    let of = |v: u8| (((v as u32).min(a) * full) >> 16) as u8;
                    out.copy_from_slice(&[of(c[2]), of(c[1]), of(c[0]), a as u8]);
                }
            }
        }
        out
    }

    /// Puts the box onto the picture so far.
    fn onto(&self, all: &mut [u8], part: &[u8]) {
        let (tile, wide) = (head(2), head(0));
        for (x, y) in self.lines(tile) {
            let from = (y * self.area[2] * tile + x) * 4;
            let to = ((self.area[1] * tile + y) * wide + self.area[0] * tile + x) * 4;
            all[to..to + tile * 4].copy_from_slice(&part[from..from + tile * 4]);
        }
    }
}

/// One of the still pictures.
fn still(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    pictures::decode(bytes, u32::MAX).ok().map(Arc::new)
}

pub struct Show {
    moments: Entity<Moments>,
    /// The film's picture now; `old`: those the window can forget once another is drawn.
    now: Option<Arc<RenderImage>>,
    old: Vec<Arc<RenderImage>>,
    /// The attack whose film runs or ran.
    rolled: Option<u64>,
    stills: Option<[Arc<RenderImage>; 2]>,
    _watch: Subscription,
}

impl Show {
    pub fn new(moments: Entity<Moments>, cx: &mut Context<Self>) -> Self {
        let watch = cx.observe(&moments, |_, _, cx| cx.notify());
        Self { moments, now: None, old: Vec::new(), rolled: None, stills: None, _watch: watch }
    }

    /// The show's clock; None once it is over or taken back.
    fn clock(&self, cx: &App) -> Option<f32> {
        let a = &self.moments.read(cx).attacks;
        a.run.as_ref().filter(|r| r.stage != Stage::Lost).and(a.clock())
    }

    fn put(&mut self, picture: Option<Arc<RenderImage>>, cx: &mut Context<Self>) {
        self.old.extend(std::mem::replace(&mut self.now, picture));
        cx.notify();
    }

    /// Runs the film along the show's clock: a few frames are worked out ahead on other threads, each waits for its moment.
    /// Nothing of it stays once the show is over.
    fn roll(&mut self, cx: &mut Context<Self>) {
        let run = self.moments.read(cx).attacks.run.as_ref().map(|r| r.seq);
        if std::mem::replace(&mut self.rolled, run) == run {
            return;
        }
        cx.spawn(async move |this, cx| {
            let clock = |cx: &mut AsyncApp| this.update(cx, |s, cx| s.clock(cx).filter(|_| s.rolled == run)).ok().flatten();
            let mut all = vec![0; head(0) * head(1) * 4];
            let mut film = film();
            let mut ahead = VecDeque::new();
            let mut late = 0;
            'film: loop {
                while ahead.len() < AHEAD && let Some(piece) = film.next() {
                    ahead.push_back((piece.at, cx.background_spawn(async move { (piece.unpack(), piece) })));
                }
                let Some((at, work)) = ahead.pop_front() else { break };
                let (part, piece) = work.await;
                let now = loop {
                    let Some(now) = clock(cx) else { break 'film };
                    if at <= now {
                        break now;
                    }
                    cx.background_executor().timer(Duration::from_secs_f32(((at - now) / 1000.0).max(0.001))).await;
                };
                // Behind, with the next one due already: it is only taken over, so the film catches up. Every fourth shows anyway.
                late = if late < 3 && ahead.front().is_some_and(|n| n.0 <= now) { late + 1 } else { 0 };
                let shown = late == 0;
                let picture;
                (all, picture) = cx
                    .background_spawn(async move {
                        piece.onto(&mut all, &part);
                        let picture = shown.then(|| image::RgbaImage::from_raw(head(0) as u32, head(1) as u32, all.clone()).expect("the film's size"));
                        (all, picture)
                    })
                    .await;
                let Some(picture) = picture else { continue };
                let picture = Arc::new(RenderImage::new(SmallVec::from_elem(image::Frame::new(picture), 1)));
                if this.update(cx, |s, cx| s.put(Some(picture), cx)).is_err() {
                    break;
                }
            }
            drop((all, ahead));
            let _ = this.update(cx, |s, cx| {
                if s.rolled == run {
                    s.put(None, cx);
                }
            });
            crate::tidy(cx);
        })
        .detach();
    }

    /// Reduced motion: the frame from the lock-on, the cracks from the blast until the glass is sealed.
    fn calm(&mut self, clock: f32, window: &mut Window) -> Vec<(Arc<RenderImage>, f32)> {
        let [frame, cracks] = self.stills.get_or_insert_with(|| [FRAME, CRACKS].map(|b| still(b).expect("one of our own pictures")));
        let shown = along(&[(t_ms::LOCK_START, 0.0), (t_ms::LOCK_START + 300.0, 1.0), (13_800.0, 1.0), (14_300.0, 0.0)], clock);
        let broken = along(&[(t_ms::HITS[2], 0.0), (t_ms::HITS[2] + 400.0, 1.0), (t_ms::SEAL, 1.0), (t_ms::SEAL + 400.0, 0.0)], clock);
        // Frames only while one of them fades.
        if [shown, broken].iter().any(|k| *k > 0.0 && *k < 1.0) {
            window.request_animation_frame();
        }
        // The cracks' picture has the frame too: it covers the other one.
        vec![(frame.clone(), shown), (cracks.clone(), broken)]
    }
}

/// A slanted plate as CSS's skewX(-12deg) makes it, with its line, its light and stripes at its ends.
fn plate(line: f32, line_color: Hsla, light: BoxShadow, stripes: bool) -> Div {
    let slant = |b: Bounds<Pixels>, inset: Pixels| {
        let b = b.dilate(-inset);
        let dx = b.size.height * 0.2126 / 2.0;
        [b.origin + point(dx, px(0.0)), b.top_right() + point(dx, px(0.0)), b.bottom_right() - point(dx, px(0.0)), b.bottom_left() - point(dx, px(0.0))]
    };
    let drawn = canvas(|_, _, _| {}, move |b, _, window, _| {
        window.paint_drop_shadows(b, Corners::default(), &[light]);
        let (out, inn) = (slant(b, px(0.0)), slant(b, px(line)));
        bars(window, rgb(18, 7, 2).opacity(0.95), [inn].into_iter());
        bars(window, line_color, (0..4).map(|i| [out[i], out[(i + 1) % 4], inn[(i + 1) % 4], inn[i]]));
        if !stripes {
            return;
        }
        let b = b.dilate(-px(line));
        let (h, wide) = (b.size.height, px(28.0));
        let at = |x: Pixels, y: Pixels| point(x + (h / 2.0 - (y - b.top())) * 0.2126, y);
        let ends = [b.left(), b.right() - wide];
        for left in ends {
            bars(window, hex(0x1c0d04), [[at(left, b.top()), at(left + wide, b.top()), at(left + wide, b.bottom()), at(left, b.bottom())]].into_iter());
        }
        let mask = ContentMask { bounds: Bounds::new(point(b.left() - h, b.top()), size(b.size.width + h * 2.0, h)) };
        window.with_content_mask(Some(mask), |window| {
            // Nine points of amber, nine of dark, leaning right.
            let (step, thick) = (px(25.46), px(12.73));
            let all = ends.into_iter().flat_map(|left| {
                (0..=((h + wide) / step) as usize + 1).map(move |i| {
                    let y = b.top() + step * i as f32;
                    [at(left, y), at(left + wide, y - wide), at(left + wide, y - wide + thick), at(left, y + thick)]
                })
            });
            bars(window, hex(AMBER), all);
        });
    });
    div().relative().flex().items_center().font_family(sans()).child(drawn.absolute().inset_0().size_full())
}

impl Render for Show {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for image in self.old.drain(..) {
            let _ = window.drop_image(image);
        }
        let calm = cx.reduce_motion();
        let clock = self.clock(cx);
        let mut pictures = Vec::new();
        match clock {
            Some(clock) if calm => pictures = self.calm(clock, window),
            Some(_) => {
                self.roll(cx);
                pictures.extend(self.now.clone().map(|p| (p, 1.0)));
            }
            None => self.stills = None,
        }
        let (run, danger, hit) = {
            let a = &self.moments.read(cx).attacks;
            (a.run.clone(), a.danger.clone(), a.plate.clone())
        };
        let screen = window.viewport_size();
        let (w, h) = (screen.width.as_f32(), screen.height.as_f32());

        // How a strip comes and goes: its time so far, how long it stays, how it slides in.
        let moves = |ms: f32, long: f32, come: f32, from: f32| {
            let into = (ms / come).clamp(0.0, 1.0);
            let out = ((ms - (long - LEAVE_MS)) / LEAVE_MS).clamp(0.0, 1.0);
            let e = 1.0 - (1.0 - into).powi(3);
            (if calm { into.min(1.0 - out) } else { e * (1.0 - out) }, if calm { (0.0, 0.0) } else { (from * (1.0 - e), -14.0 * out) })
        };
        let strip = if let Some(d) = danger {
            let ms = d.t0.elapsed().as_secs_f32() * 1000.0;
            let (shown, (x, y)) = moves(ms, BANNER_MS as f32, 340.0, -40.0);
            // A pulse and a blink on each of the alarm's three whoops.
            let whoop = (!calm && (120.0..1740.0).contains(&ms)).then(|| ((ms - 120.0) % 540.0) / 540.0);
            let pulse = whoop.map_or(0.0, |p| along(&[(0.0, 0.0), (0.45, 1.0), (1.0, 0.0)], p));
            let sign = if whoop.is_some_and(|p| p >= 0.5) { 0.25 } else { 1.0 };
            let line: Hsla = Rgba { r: 1.0, g: (106.0 + 86.0 * pulse) / 255.0, b: (26.0 + 48.0 * pulse) / 255.0, a: 1.0 }.into();
            let taunt = "hahaha yowai mo";
            let who = rich(&t("attack.danger.who"), &[("name", &d.name)]).into_iter().map(|(text, tone)| {
                div().child(text).when(tone == Tone::Bold, |d| d.text_color(hex(0xffd9a8)).font_weight(FontWeight::EXTRA_BOLD))
            });
            let banner = plate(2.0, line, glow(hex(0xff6014).opacity(0.55 + 0.35 * pulse), px(17.0 + 10.0 * pulse)), true)
                .id("danger")
                .min_w(px(540.0f32.min(w * 0.86)))
                .max_w(px(w * 0.92))
                .aria_label(format!("{} {taunt}", tp("attack.danger.aria", &[("name", &d.name)])))
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .mx(px(28.0))
                        .pt(px(12.0))
                        .px(px(30.0))
                        .pb(px(14.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .child(
                            div()
                                .flex()
                                .gap(px(13.0))
                                .text_size(px(46.0))
                                .line_height(px(46.0))
                                .font_weight(FontWeight::BLACK)
                                .text_color(hex(AMBER))
                                .child(div().opacity(sign).child("\u{26A0}\u{fe0e}"))
                                .child(spaced(&t("attack.danger"), 0.2, px(46.0))),
                        )
                        .child(div().mt(px(8.0)).flex().items_center().max_w_full().overflow_hidden().whitespace_nowrap().text_size(px(17.0)).line_height(relative(1.25)).font_weight(FontWeight::SEMIBOLD).text_color(hex(CREAM)).children(d.admin.then(admin_mark)).children(who))
                        .child(div().mt(px(4.0)).text_size(px(15.0)).line_height(relative(1.25)).font_weight(FontWeight::BOLD).italic().text_color(hex(AMBER)).child(format!("\u{201c}{taunt}\u{201d}"))),
                );
            Some((banner, shown, x, y))
        } else if let Some(r) = run.filter(|r| r.stage == Stage::Lost || r.began.elapsed().as_millis() < STRIP_MS as u128) {
            let lost = r.stage == Stage::Lost;
            let ms = if lost { r.t0 } else { r.began }.elapsed().as_secs_f32() * 1000.0;
            let (shown, (x, y)) = moves(ms, if lost { LOST_MS } else { STRIP_MS } as f32, 180.0, -24.0);
            let pulse = if calm || lost { 0.0 } else { 0.5 - 0.5 * ((ms - 180.0).max(0.0) / 1000.0 * std::f32::consts::TAU).cos() };
            let (text, aria) = if lost { ("attack.lost", "attack.lost.aria") } else { ("attack.lock", "attack.lock.aria") };
            let strip = plate(2.0, hex(HOT), glow(hex(0xff6014).opacity(0.4 + 0.2 * pulse), px(11.0 + 5.0 * pulse)), false)
                .id("lock")
                .min_w(px(430.0f32.min(w * 0.86)))
                .gap(px(12.0))
                .pl(px(28.0))
                .pr(px(26.0))
                .pt(px(6.0))
                .pb(px(7.0))
                .aria_label(t(aria))
                .child(orbiterm_ui::icon(RETICLE, 26.0 / 12.5, hex(AMBER)).size(px(26.0)).relative().flex_none())
                .child(div().relative().text_size(px(28.0)).line_height(px(28.0)).font_weight(FontWeight::EXTRA_BOLD).text_color(hex(if lost { 0xffd9a8 } else { AMBER })).child(spaced(&t(text), 0.2, px(28.0))));
            Some((strip, shown, x, y))
        } else if let Some(p) = hit {
            let ms = p.t0.elapsed().as_secs_f32() * 1000.0;
            let (shown, (x, _)) = moves(ms, HIT_PLATE_MS as f32, 280.0, -40.0);
            let photo = p.avatar.as_deref().filter(|a| a.starts_with("http")).and_then(|a| pictures::picture(a, 72, cx));
            let name: String = p.name.chars().take(40).collect();
            let strip = plate(1.0, hex(HOT), glow(hex(0xff6014).opacity(0.35), px(9.0)), false)
                .id("hit")
                .gap(px(10.0))
                .max_w(px(w * 0.86))
                .pt(px(7.0))
                .pr(px(18.0))
                .pb(px(8.0))
                .pl(px(14.0))
                .aria_label(plain(&t("attack.hitToast"), &[("name", &name)]))
                .children(photo.map(|p| img(p).relative().size(px(24.0)).rounded(px(2.0)).object_fit(ObjectFit::Cover)))
                .child(div().relative().text_size(px(16.0)).font_weight(FontWeight::EXTRA_BOLD).text_color(hex(AMBER)).child("\u{2715}"))
                .child(div().relative().text_size(px(16.0)).font_weight(FontWeight::EXTRA_BOLD).text_color(hex(AMBER)).child(spaced(&t("attack.hit"), 0.16, px(16.0))))
                .child(div().relative().min_w_0().truncate().text_size(px(15.0)).font_weight(FontWeight::SEMIBOLD).text_color(hex(CREAM)).child(name));
            Some((strip, shown, x, 0.0))
        } else {
            None
        };
        if strip.is_some() {
            window.request_animation_frame();
        }
        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .children(pictures.into_iter().filter(|p| p.1 > 0.0).map(|(picture, k)| {
                let drawn = canvas(|_, _, _| {}, move |b, _, window, _| {
                    let _ = window.paint_image(b, b, Corners::default(), picture, 0, false);
                });
                div().absolute().inset_0().opacity(k).child(drawn.size_full())
            }))
            .children(strip.map(|(strip, shown, x, y)| div().absolute().top(px(h * 0.12 + y)).left(px(x)).w_full().flex().justify_center().child(strip.opacity(shown))))
    }
}

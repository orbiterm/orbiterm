//! The spaceship attack on the screen: the show (the ship, its shots, the cockpit's frame, the glass that cracks and seals), and over
//! it the strips (strips.rs). Every click passes through the window it is in. On the Mac the show is drawn live (`show3d`), made
//! ready while the lock-on is held back; if that fails or is late, and with reduced motion, two still pictures fade in and out
//! instead. On Windows it is a film: compiling the shaders on a weak GPU takes longer than the lock-on may wait.
//!
//! The film, `assets/show.bin`, was made from the web page's scene (attack3d/scene3d.js), drawn without its noise at 1600x960 and
//! 30 frames a second from -1600 ms on the show's clock: "OSHW", then width, height, tile, rate and count as u16; for each frame
//! the box of 64 px tiles that changed (x, y, w, h in tiles, a u32 length; w 0: nothing changed), a bit for each of its tiles, and
//! a WebP of the box with the colour times its opacity, and under it the opacity as grey.

use crate::attack::{Stage, t_ms};
#[cfg(not(windows))]
use crate::attack::Live;
use crate::model::Moments;
use crate::ease::along;
use crate::strips;
use crate::words::Shelf;
use gpui::prelude::*;
use gpui::*;
#[cfg(not(windows))]
use crate::show3d::compose::Show3d;
#[cfg(not(windows))]
use orbiterm_gpu::{Gpu, Picture, Screen, picture};
use orbiterm_ui::pictures;
#[cfg(windows)]
use smallvec::SmallVec;
#[cfg(windows)]
use std::collections::VecDeque;
use std::sync::Arc;
#[cfg(windows)]
use std::time::Duration;

#[cfg(windows)]
const FILM: &[u8] = include_bytes!("../assets/show.bin");
const FRAME: &[u8] = include_bytes!("../assets/calm-frame.webp");
const CRACKS: &[u8] = include_bytes!("../assets/calm-cracks.webp");

/// This many frames are worked out at once, so a busy computer keeps up too.
#[cfg(windows)]
const AHEAD: usize = 3;

/// One frame that changes something: when it is due, the box of tiles it is about, which of them it has, and their picture.
#[cfg(windows)]
struct Piece {
    at: f32,
    area: [usize; 4],
    marks: &'static [u8],
    webp: &'static [u8],
}

#[cfg(windows)]
fn head(i: usize) -> usize {
    u16::from_le_bytes([FILM[4 + i * 2], FILM[5 + i * 2]]) as usize
}

/// The film's frames in order.
#[cfg(windows)]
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

#[cfg(windows)]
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

pub struct Show {
    moments: Entity<Moments>,
    /// The film's picture now; `old`: those the window can forget once another is drawn.
    #[cfg(windows)]
    now: Option<Arc<RenderImage>>,
    #[cfg(windows)]
    old: Vec<Arc<RenderImage>>,
    /// The attack whose film runs or ran.
    #[cfg(windows)]
    rolled: Option<u64>,
    /// The live show: being made ready, or drawing.
    #[cfg(not(windows))]
    live: Option<Live3>,
    /// The two still pictures once they are needed; empty while they are unpacked.
    stills: Option<Vec<Arc<RenderImage>>>,
    /// The big words of the strip there is.
    words: Shelf,
    _watch: Subscription,
}

/// Everything the live show holds: the GPU frames and the scene. Dropped when the attack is over.
#[cfg(not(windows))]
struct Engine {
    seq: u64,
    screen: Screen,
    show: Show3d,
}

#[cfg(not(windows))]
impl Engine {
    /// Everything of it goes, the memory back to the system; on another thread, it takes a moment.
    async fn let_go(self, cx: &AsyncApp) {
        cx.background_spawn(async move { drop(self) }).await;
        crate::tidy(cx);
    }
}

#[cfg(not(windows))]
enum Live3 {
    Building(u64),
    Ready(Engine),
}

/// The live show's picture size: the window in device pixels, at most 1.5 per point and 2560 x 1440 in all.
#[cfg(not(windows))]
fn live_size(window: &Window) -> (u32, u32) {
    let (v, s) = (window.viewport_size(), window.scale_factor().min(1.5));
    let (w, h) = (v.width.as_f32() * s, v.height.as_f32() * s);
    let k = (2560.0 / w).min(1440.0 / h).min(1.0);
    (((w * k).round() as u32).max(16), ((h * k).round() as u32).max(16))
}

#[cfg(not(windows))]
fn build(size: (u32, u32)) -> anyhow::Result<(Screen, Show3d)> {
    let gpu = Gpu::get()?;
    let screen = Screen::new(&gpu, size.0, size.1)?;
    let show = Show3d::new(&gpu, size, true)?;
    Ok((screen, show))
}

impl Show {
    pub fn new(moments: Entity<Moments>, cx: &mut Context<Self>) -> Self {
        let watch = cx.observe(&moments, |_, _, cx| cx.notify());
        // The window goes with the attack, and this with it.
        #[cfg(not(windows))]
        cx.on_release(|s: &mut Self, cx| s.let_go(cx)).detach();
        Self {
            moments,
            #[cfg(windows)]
            now: None,
            #[cfg(windows)]
            old: Vec::new(),
            #[cfg(windows)]
            rolled: None,
            #[cfg(not(windows))]
            live: None,
            stills: None,
            words: Shelf::default(),
            _watch: watch,
        }
    }

    /// The show's clock; None once it is over or taken back.
    fn clock(&self, cx: &App) -> Option<f32> {
        let a = &self.moments.read(cx).attacks;
        a.run.as_ref().filter(|r| r.stage != Stage::Lost).and(a.clock())
    }

    #[cfg(windows)]
    fn put(&mut self, picture: Option<Arc<RenderImage>>, cx: &mut Context<Self>) {
        self.old.extend(std::mem::replace(&mut self.now, picture));
        cx.notify();
    }

    /// Runs the film along the show's clock: a few frames are worked out ahead on other threads, each waits for its moment.
    /// Nothing of it stays once the show is over.
    #[cfg(windows)]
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

    /// The live show: makes it ready when the lock-on asks, draws a frame while the show runs, lets everything go when it is over.
    /// The picture to show, or None when there is none (the stills stand in).
    #[cfg(not(windows))]
    fn tend_live(&mut self, clock: Option<f32>, window: &mut Window, cx: &mut Context<Self>) -> Option<Picture> {
        let (run, state) = {
            let a = &self.moments.read(cx).attacks;
            let run = a.run.as_ref().map(|r| r.seq);
            (run, a.live.filter(|l| Some(l.0) == run).map(|l| l.1))
        };
        let (Some(seq), Some(state)) = (run, state) else {
            self.let_go(cx);
            return None;
        };
        if state == Live::Skipped {
            self.let_go(cx);
            return None;
        }
        // The window is given the screen a moment after it opens.
        if state == Live::Pending && window.viewport_size().width >= px(600.0) && !matches!(self.live, Some(Live3::Building(q)) if q == seq) {
            self.let_go(cx);
            self.live = Some(Live3::Building(seq));
            let size = live_size(window);
            let moments = self.moments.clone();
            cx.spawn(async move |this, cx| {
                // The lock-on waits for this one.
                let mut built = match cx.background_executor().spawn_with_priority(Priority::High, async move { build(size) }).await {
                    Ok((screen, show)) => Some(Engine { seq, screen, show }),
                    Err(e) => {
                        tracing::warn!("the live show could not be made: {e:#}");
                        None
                    }
                };
                let ok = built.is_some();
                let _ = this.update(cx, |s, _| {
                    if matches!(s.live, Some(Live3::Building(q)) if q == seq) {
                        s.live = built.take().map(Live3::Ready);
                    }
                });
                let _ = moments.update(cx, |m, cx| m.live_done(seq, ok, cx));
                // Nobody waited for it any more.
                if let Some(e) = built {
                    e.let_go(cx).await;
                }
            })
            .detach();
        }
        let (Some(t), Some(Live3::Ready(e))) = (clock, self.live.as_mut()) else { return None };
        if e.seq != seq || state != Live::Ready || e.screen.gpu().is_lost() {
            return None;
        }
        if let Some(frame) = e.screen.begin() {
            let mut enc = e.screen.gpu().device.create_command_encoder(&Default::default());
            e.show.draw(&mut enc, t as f64, &frame.view);
            e.screen.finish(frame, enc);
        }
        // (None comes while nobody can see the window.)
        window.request_animation_frame();
        Some(picture(&e.screen))
    }

    #[cfg(not(windows))]
    fn let_go(&mut self, cx: &mut App) {
        if let Some(Live3::Ready(e)) = self.live.take() {
            cx.spawn(async move |cx| e.let_go(cx).await).detach();
        }
    }

    /// The two still pictures: the frame from the lock-on, the cracks from the blast until the glass is sealed.
    fn calm(&mut self, clock: f32, window: &mut Window, cx: &mut Context<Self>) -> Vec<(Arc<RenderImage>, f32)> {
        if self.stills.is_none() {
            self.stills = Some(Vec::new());
            cx.spawn(async move |this, cx| {
                let both = cx.background_spawn(async { [FRAME, CRACKS].iter().filter_map(|b| pictures::decode(b, u32::MAX).ok().map(Arc::new)).collect() }).await;
                let _ = this.update(cx, |s, cx| {
                    if s.stills.is_some() {
                        s.stills = Some(both);
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        let Some([frame, cracks]) = self.stills.as_deref() else { return Vec::new() };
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

impl Render for Show {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(windows)]
        for image in self.old.drain(..) {
            let _ = window.drop_image(image);
        }
        let calm = cx.reduce_motion();
        let clock = self.clock(cx);
        let mut pictures = Vec::new();
        #[cfg(not(windows))]
        let live = if calm { None } else { self.tend_live(clock, window, cx) };
        match clock {
            Some(clock) if calm => pictures = self.calm(clock, window, cx),
            #[cfg(windows)]
            Some(_) => {
                self.roll(cx);
                pictures.extend(self.now.clone().map(|p| (p, 1.0)));
            }
            #[cfg(not(windows))]
            Some(clock) => {
                if live.is_none() {
                    pictures = self.calm(clock, window, cx);
                }
            }
            None => self.stills = None,
        }
        let strip = strips::strip(&self.moments, &mut self.words, window, cx);
        if strip.is_some() {
            window.request_animation_frame();
        } else {
            self.words = Shelf::default();
        }
        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .children({
                #[cfg(not(windows))]
                {
                    live.map(|p| p.size_full().absolute().inset_0())
                }
                #[cfg(windows)]
                {
                    None::<Div>
                }
            })
            .children(pictures.into_iter().filter(|p| p.1 > 0.0).map(|(picture, k)| {
                let drawn = canvas(|_, _, _| {}, move |b, _, window, _| {
                    let _ = window.paint_image(b, b, Corners::default(), picture, 0, false);
                });
                div().absolute().inset_0().opacity(k).child(drawn.size_full())
            }))
            .children(strip)
    }
}

//! The flames along the screen's edges: the pages' fire shader (fire.js, `orbiterm_flame::maths`), worked out on another thread for only the strips that
//! can burn, at half the screen's points and 30 times a second while they do.

use crate::levelup::Flames;
use crate::model::FIRE_MS;
use gpui::*;
use smallvec::SmallVec;
use std::sync::Arc;

/// How long they take to catch, and to die down at the end.
const CATCH_MS: f32 = 600.0;
const DIE_MS: f32 = 1400.0;
/// The size of a tongue, in points.
const SCALE: f32 = 34.0;
/// Points of the screen for one worked out, more on a very large screen.
const COARSE: f32 = 2.0;
const MOST: f32 = 110_000.0;

/// One strip: where it goes on the screen, and its picture with the edge that isn't shown.
#[derive(Clone)]
pub struct Strip {
    place: Bounds<Pixels>,
    whole: Bounds<Pixels>,
    image: Arc<RenderImage>,
}

impl Strip {
    pub fn paint(&self, origin: Point<Pixels>, window: &mut Window) {
        let _ = window.paint_image(self.place + origin, self.whole + origin, Corners::default(), self.image.clone(), 0, false);
    }
}

/// The flames `ms` in, on a screen this large. `t`: the noise's own clock, in seconds.
pub fn draw(hot: bool, screen: (f32, f32), ms: f32, t: f32) -> Vec<Strip> {
    let look = orbiterm_flame::look(hot);
    let (w, h) = screen;
    let k = (ms / CATCH_MS).min(1.0) * ((FIRE_MS as f32 - ms) / DIE_MS).clamp(0.0, 1.0);
    if k <= 0.0 {
        return Vec::new();
    }
    let (up, side) = (h * 0.11 * look.tall, w * 0.028 * look.tall);
    let (foot, edge) = ((up * 1.5).min(h), (side * 1.5).min(w / 2.0));
    let step = COARSE.max(((w * foot + 2.0 * edge * (h - foot)) / MOST).sqrt());
    let whole = |n: f32| (n / step).ceil();
    let (wide, foot, edge, tall) = (whole(w), whole(foot), whole(edge), whole(h - whole(foot) * step));
    // Each from its lower left corner, as the shader counts, in pixels of the picture.
    [(0.0, 0.0, wide, foot), (0.0, foot, edge, tall), (w / step - edge, foot, edge, tall)]
        .into_iter()
        .map(|(left, bottom, wide, tall)| {
            // One pixel more all around, never shown: without it the edges fade into nothing and a line shows where two strips meet.
            let (cols, rows) = (wide as u32 + 2, tall as u32 + 2);
            let mut pixels = vec![0u8; (cols * rows * 4) as usize];
            for (row, line) in pixels.chunks_exact_mut(cols as usize * 4).enumerate() {
                let y = (bottom + tall + 0.5 - row as f32) * step;
                for (col, out) in line.chunks_exact_mut(4).enumerate() {
                    let x = (left + col as f32 - 0.5) * step;
                    let d = (y.max(0.0) / up).min(x.min(w - x).max(0.0) / side);
                    if d <= 1.5 {
                        burn(look, x, y, d, k, t, out);
                    }
                }
            }
            let image = image::RgbaImage::from_raw(cols, rows, pixels).expect("as many as asked");
            Strip {
                place: Bounds::new(point(px(left * step), px(h - (bottom + tall) * step)), size(px(wide * step), px(tall * step))),
                whole: Bounds::new(point(px((left - 1.0) * step), px(h - (bottom + tall + 1.0) * step)), size(px(cols as f32 * step), px(rows as f32 * step))),
                image: Arc::new(RenderImage::new(SmallVec::from_elem(image::Frame::new(image), 1))),
            }
        })
        .collect()
}

/// One pixel, blue first.
fn burn(look: &orbiterm_flame::Look, x: f32, y: f32, d: f32, k: f32, t: f32, out: &mut [u8]) {
    let [r, g, b, a] = orbiterm_flame::maths::pixel(look, x, y, d, k, t, SCALE);
    if a <= 0.0 {
        return;
    }
    for (o, v) in out.iter_mut().zip([b / a, g / a, r / a, a]) {
        *o = (v.clamp(0.0, 1.0) * 255.0) as u8;
    }
}

/// The flames as a view shows them: the newest strips, and the last ones until the window lets go of them.
#[derive(Default)]
pub struct Blaze {
    pub strips: Vec<Strip>,
    old: Vec<Strip>,
    screen: Size<Pixels>,
    running: bool,
}

impl Blaze {
    /// Lets the window forget the pictures it no longer shows, and takes its size for the next ones.
    pub fn look(&mut self, window: &mut Window) {
        self.screen = window.viewport_size();
        for s in self.old.drain(..) {
            let _ = window.drop_image(s.image);
        }
    }

    fn put(&mut self, strips: Vec<Strip>) {
        self.old.append(&mut self.strips);
        self.strips = strips;
    }
}

/// Keeps `blaze` burning for as long as `flames` says; `calm`: the same tongues all the time, only brighter and dimmer.
pub fn keep<V: 'static>(blaze: impl Fn(&mut V) -> &mut Blaze + 'static, flames: impl Fn(&V, &App) -> Option<Flames> + 'static, now: &mut V, calm: bool, cx: &mut Context<V>) {
    if std::mem::replace(&mut blaze(now).running, true) {
        return;
    }
    let seed = (crate::now_ms() % 97) as f32;
    cx.spawn(async move |this, cx| {
        while let Ok(Some((f, screen))) = this.update(cx, |v, cx| flames(v, cx).map(|f| (f, blaze(v).screen))) {
            let screen = (screen.width.as_f32(), screen.height.as_f32());
            let ms = f.t0.elapsed().as_secs_f32() * 1000.0;
            let t = seed + if calm { 0.0 } else { ms / 1000.0 };
            let next = cx.background_executor().timer(std::time::Duration::from_millis(33));
            let strips = cx.background_spawn(async move { draw(f.hot, screen, ms, t) }).await;
            let shown = this.update(cx, |v, cx| {
                blaze(v).put(strips);
                cx.notify();
            });
            if shown.is_err() {
                return;
            }
            next.await;
        }
        let _ = this.update(cx, |v, cx| {
            let b = blaze(v);
            b.put(Vec::new());
            b.running = false;
            cx.notify();
        });
    })
    .detach();
}

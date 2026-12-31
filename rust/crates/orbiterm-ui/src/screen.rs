//! The page's own look (style.css `body`): the bloom behind everything, the scan lines and the vignette over it.
//! Two small pictures per theme, stretched by the graphics card; the scan lines are one thin quad every 3 px.

use gpui::prelude::*;
use gpui::*;
use image::Frame;
use orbiterm_base::themes;
use parking_lot::Mutex;
use smallvec::SmallVec;
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, LazyLock};

const W: usize = 256;
const H: usize = 160;

type Pair = (Arc<RenderImage>, Arc<RenderImage>);
static CACHE: LazyLock<Mutex<HashMap<String, Pair>>> = LazyLock::new(Default::default);

fn picture(pixels: Vec<u8>) -> Arc<RenderImage> {
    let image = image::RgbaImage::from_raw(W as u32, H as u32, pixels).expect("size");
    Arc::new(RenderImage::new(SmallVec::from_elem(Frame::new(image), 1)))
}

/// `radial-gradient(ellipse at 50% 40%, bloom 0%, bg 70%)` and `radial-gradient(ellipse at center, transparent 62%, rgba(0,0,0,.5) 100%)`.
fn build() -> Pair {
    let (bloom, bg) = {
        let t = themes::current();
        (t.rgb("bloom"), t.rgb("bg"))
    };
    let mix = |a: f64, b: f64, k: f64| (a + (b - a) * k).clamp(0.0, 1.0);
    let byte = |v: f64| (v * 255.0).round() as u8;
    let (mut ground, mut vignette) = (Vec::with_capacity(W * H * 4), Vec::with_capacity(W * H * 4));
    for y in 0..H {
        for x in 0..W {
            let (u, v) = ((x as f64 + 0.5) / W as f64, (y as f64 + 0.5) / H as f64);
            let r = std::f64::consts::SQRT_2;
            let t = (((u - 0.5) / (0.5 * r)).powi(2) + ((v - 0.4) / (0.6 * r)).powi(2)).sqrt();
            let k = (t / 0.7).min(1.0);
            // Blue first: the windows draw BGRA.
            ground.extend([byte(mix(bloom.b, bg.b, k)), byte(mix(bloom.g, bg.g, k)), byte(mix(bloom.r, bg.r, k)), 255]);
            let t = (((u - 0.5).powi(2) + (v - 0.5).powi(2)) / 0.5).sqrt();
            let a = if t <= 0.62 { 0.0 } else { 0.5 * ((t - 0.62) / 0.38).min(1.0) };
            vignette.extend([0, 0, 0, byte(a)]);
        }
    }
    (picture(ground), picture(vignette))
}

fn pictures() -> Pair {
    let id = themes::current().spec.id.clone();
    CACHE.lock().entry(id).or_insert_with(build).clone()
}

/// The bloom behind the page: the first child of the window.
pub fn ground() -> AnyElement {
    if super::shape::current().flat {
        return super::hand::page_light().unwrap_or_else(|| div().into_any_element());
    }
    img(pictures().0).absolute().inset_0().size_full().object_fit(ObjectFit::Fill).into_any_element()
}

thread_local! {
    static ABOVE: Rc<Cell<Bounds<Pixels>>> = Rc::default();
}

/// Where the top bar's identity corner stands: it sits above the scan lines and the vignette (`z-index: 51`).
pub fn above() -> Rc<Cell<Bounds<Pixels>>> {
    ABOVE.with(Rc::clone)
}

/// `whole` without `hole`, as up to four rectangles.
fn without(whole: Bounds<Pixels>, hole: Bounds<Pixels>) -> Vec<Bounds<Pixels>> {
    let h = hole.intersect(&whole);
    if h.size.width <= px(0.0) || h.size.height <= px(0.0) {
        return vec![whole];
    }
    vec![
        Bounds::from_corners(whole.origin, point(whole.right(), h.top())),
        Bounds::from_corners(point(whole.left(), h.bottom()), whole.bottom_right()),
        Bounds::from_corners(point(whole.left(), h.top()), point(h.left(), h.bottom())),
        Bounds::from_corners(point(h.right(), h.top()), point(whole.right(), h.bottom())),
    ]
}

fn paint(whole: Bounds<Pixels>, part: Bounds<Pixels>, vignette: &Arc<RenderImage>, window: &mut Window) {
    if part.size.width <= px(0.0) || part.size.height <= px(0.0) {
        return;
    }
    let ink = hsla(0.0, 0.0, 1.0, 0.022);
    window.with_content_mask(Some(ContentMask { bounds: part }), |window| {
        let _ = window.paint_image(whole, whole, Corners::default(), vignette.clone(), 0, false);
        // Counted from the bottom, as the gradient runs (`0deg`).
        let mut y = whole.bottom() - px(1.0);
        while y > whole.top() - px(1.0) {
            if y + px(1.0) > part.top() && y < part.bottom() {
                window.paint_quad(fill(Bounds::new(point(whole.left(), y), size(whole.size.width, px(1.0))), ink));
            }
            y -= px(3.0);
        }
    });
}

/// The same over the ground of the identity corner, whose words and picture alone sit above it: the corner's first child.
pub fn under_corner() -> impl IntoElement {
    let vignette = pictures().1;
    canvas(
        |_, _, _| {},
        move |part, _, window, _| {
            if !super::shape::current().flat {
                paint(Bounds::new(Point::default(), window.viewport_size()), part, &vignette, window);
            }
        },
    )
    .absolute()
    .inset_0()
}

/// The scan lines and the vignette over the window, left out where `hole` lies (a terminal is not under them) and where the
/// identity corner stands. Nothing for a theme that turns them off.
pub fn lines(hole: Option<Bounds<Pixels>>) -> impl IntoElement {
    let vignette = pictures().1;
    let on = !super::shape::current().flat;
    let above = above();
    canvas(
        |_, _, _| {},
        move |whole, _, window, _| {
            if !on {
                return;
            }
            let mut parts = vec![whole];
            for h in hole.into_iter().chain((above.get().size.width > px(0.0)).then(|| above.get())) {
                parts = parts.into_iter().flat_map(|p| without(p, h)).collect();
            }
            for part in parts {
                paint(whole, part, &vignette, window);
            }
        },
    )
    .absolute()
    .size_full()
}

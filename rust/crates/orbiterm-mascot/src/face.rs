//! What is in her window: the picture of the figure, her speech bubble and the sparkles. All of it is GPUI; the window itself is
//! see-through, and what it shows is what the brain says (`brain::View`).

use crate::brain::{self, FxKind, Placement};
use gpui::prelude::*;
use gpui::*;
use orbiterm_gpu::{Screen, picture};
use std::cell::Cell;
use std::rc::Rc;

/// The bubble's text is at most this wide (the page's `max-width`, which is the content box); padding and border come on top.
const TEXT_MAX: f32 = 240.0;
const BUBBLE_MAX: f32 = TEXT_MAX + 22.0;
const FONT: &str = ".SystemUIFont";
/// The room around the anchor that the bubble is laid out in (it is centred on the anchor inside it).
const BUBBLE_ROOM_H: f32 = 160.0;
const SPARK_SECS: f32 = 1.1;
const ZZZ_SECS: f32 = 2.4;
const BORDER: u32 = 0xf88008a6;
const BORDER_ALERT: u32 = 0xff4d4dd9;
const BACKGROUND: u32 = 0x160d07eb;
/// A bubble fades in and out this fast, in seconds.
const FADE: f32 = 0.18;

/// How large the bubble with a text is, in px: the text is shaped with the font the bubble is drawn in, wrapped at the page's width,
/// with the page's letter spacing (0.01 em) added to each line.
pub fn bubble_box(shaper: &WindowTextSystem, text: &str) -> (f32, f32) {
    let mut face = font(FONT);
    face.weight = FontWeight::SEMIBOLD;
    let run = TextRun { len: text.len(), font: face, color: black(), background_color: None, underline: None, strikethrough: None };
    let lines = shaper.shape_text(text.to_owned().into(), px(12.0), &[run], Some(px(TEXT_MAX)), None).ok();
    let (mut w, mut h) = (0.0f32, 0.0f32);
    for l in lines.iter().flatten() {
        let size = l.size(px(12.0 * 1.3));
        let chars = l.text.chars().count() as f32;
        let spaced = if l.wrap_boundaries.is_empty() { f32::from(size.width) + 0.12 * chars } else { f32::from(size.width) };
        w = w.max(spaced.min(TEXT_MAX));
        h += f32::from(size.height);
    }
    ((w + 22.0).round(), (h + 14.0).round())
}

/// `bubble_box` for the figure, which asks from any thread.
pub fn measurer(system: std::sync::Arc<TextSystem>) -> impl Fn(&str) -> (f32, f32) + Send + 'static {
    move |text: &str| bubble_box(&WindowTextSystem::new(system.clone()), text)
}

/// What the window tells its owner.
pub struct Calls {
    /// The primary button went down at this point of the page.
    pub down: Rc<dyn Fn(f32, f32, &mut App)>,
    pub up: Rc<dyn Fn(&mut App)>,
    /// The pointer moved over the window, at this point of the page.
    pub moved: Rc<dyn Fn(f32, f32, &mut App)>,
    /// The window's scale is not what her picture was made for.
    pub refit: Rc<dyn Fn(&mut App)>,
}

pub struct Face {
    screen: Option<Screen>,
    /// Where her picture goes in the window: x, y, width, height.
    rect: (f32, f32, f32, f32),
    view: Option<brain::View>,
    /// How much of the bubble shows, 0 to 1.
    fade: f32,
    calls: Calls,
    /// The scale her picture was made for.
    ratio: Rc<Cell<f32>>,
}

impl Face {
    pub fn new(ratio: Rc<Cell<f32>>, calls: Calls) -> Face {
        Face { screen: None, rect: (0.0, 0.0, 0.0, 0.0), view: None, fade: 0.0, calls, ratio }
    }

    /// The picture she is drawn into, once there is one.
    pub fn set_screen(&mut self, screen: Screen, cx: &mut Context<Self>) {
        self.screen = Some(screen);
        cx.notify();
    }

    /// What she is doing now; `dt` seconds since the last time.
    pub fn show(&mut self, view: brain::View, rect: (f32, f32, f32, f32), dt: f32, cx: &mut Context<Self>) {
        let target = view.bubble.as_ref().is_some_and(|b| b.shown) as u8 as f32;
        let step = dt / FADE;
        self.fade = if self.fade < target { (self.fade + step).min(target) } else { (self.fade - step).max(target) };
        self.view = Some(view);
        self.rect = rect;
        cx.notify();
    }
}

impl Render for Face {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ratio = window.scale_factor().min(2.0);
        if (ratio - self.ratio.get()).abs() > 0.01 {
            let refit = self.calls.refit.clone();
            window.defer(cx, move |_, cx| refit(cx));
        }
        let height = f32::from(window.viewport_size().height);
        let down = self.calls.down.clone();
        let up = self.calls.up.clone();
        let moved = self.calls.moved.clone();
        let mut root = div()
            .size_full()
            .relative()
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, move |e, _, cx| down(f32::from(e.position.x), f32::from(e.position.y), cx))
            .on_mouse_up(MouseButton::Left, move |_, _, cx| up(cx))
            .on_mouse_move(move |e, _, cx| moved(f32::from(e.position.x), f32::from(e.position.y), cx));
        if let Some(screen) = &self.screen {
            let (x, y, w, h) = self.rect;
            root = root.child(picture(screen).absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h)));
        }
        if let Some(view) = &self.view {
            for fx in &view.fx {
                let (dur, size) = match fx.kind {
                    FxKind::Spark(_) => (SPARK_SECS, 15.0),
                    FxKind::Zzz => (ZZZ_SECS, 13.0),
                };
                let p = (view.now as f32 - fx.born as f32 - fx.delay) / dur;
                if !(0.0..1.0).contains(&p) {
                    continue;
                }
                root = root.child(spark(fx, p, size));
            }
            if let Some(b) = &view.bubble
                && self.fade > 0.01
            {
                let (box_w, _) = bubble_box(window.text_system(), &b.text);
                root = root.child(bubble(b, self.fade, box_w, height));
            }
        }
        root
    }
}

/// One sparkle or z at progress `p` of its life, as the page's keyframes move it.
fn spark(fx: &brain::Fx, p: f32, size: f32) -> AnyElement {
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    match fx.kind {
        FxKind::Spark(c) => {
            let (opacity, scale, up, turn) = if p < 0.25 {
                let t = p / 0.25;
                (t, lerp(0.4, 1.15, t), lerp(0.5, 0.8, t), lerp(0.0, 12.0, t))
            } else {
                let t = (p - 0.25) / 0.75;
                (1.0 - t, lerp(1.15, 0.7, t), lerp(0.8, 1.8, t), lerp(12.0, 35.0, t))
            };
            let side = size * scale;
            let (x, y) = (fx.x - side * 0.5, fx.y - side * up);
            // The glow: the page's `text-shadow: 0 0 8px rgba(248, 128, 8, 0.85)`.
            let light = BoxShadow { color: hsla(0.07, 0.94, 0.5, 0.85), offset: point(px(0.0), px(0.0)), blur_radius: px(8.0), spread_radius: px(0.0), inset: false };
            let glow = canvas(|_, _, _| (), move |b, _, window, _| window.paint_drop_shadows(b, Corners::all(b.size.height / 2.0), &[light])).absolute().left(px(side * 0.25)).top(px(side * 0.25)).size(px(side * 0.5));
            let star = canvas(
                |_, _, _| (),
                move |b, _, window, _| {
                    let (points, inner, line) = match c {
                        '★' => (5, 0.42, false),
                        '✧' => (4, 0.3, true),
                        _ => (4, 0.3, false),
                    };
                    let (cx, cy) = (f32::from(b.center().x), f32::from(b.center().y));
                    let r = f32::from(b.size.width) * 0.5;
                    let mut path = if line { PathBuilder::stroke(px(1.2)) } else { PathBuilder::fill() };
                    let turn = turn.to_radians();
                    for k in 0..points * 2 {
                        let rr = if k % 2 == 0 { r } else { r * inner };
                        let a = turn + std::f32::consts::PI * k as f32 / points as f32 - std::f32::consts::FRAC_PI_2;
                        let pt = point(px(cx + rr * a.cos()), px(cy + rr * a.sin()));
                        if k == 0 {
                            path.move_to(pt);
                        } else {
                            path.line_to(pt);
                        }
                    }
                    path.close();
                    if let Ok(path) = path.build() {
                        window.paint_path(path, rgb(0xffd23f));
                    }
                },
            )
            .absolute()
            .size_full();
            div().absolute().left(px(x)).top(px(y)).size(px(side)).opacity(opacity.clamp(0.0, 1.0)).child(glow).child(star).into_any_element()
        }
        FxKind::Zzz => {
            let o = if p < 0.2 { p / 0.2 * 0.95 } else { 0.95 * (1.0 - (p - 0.2) / 0.8) };
            let font = size * lerp(0.8, 1.15, p);
            let (x, y) = (fx.x - font * lerp(0.5, 0.2, p), fx.y - 44.0 * p);
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .opacity(o.clamp(0.0, 1.0))
                .text_size(px(font))
                .line_height(relative(1.0))
                .text_color(rgb(0xffb057))
                .font_weight(FontWeight::BOLD)
                .child("z")
                .into_any_element()
        }
    }
}

/// Which side of the bubble its tail is on.
#[derive(Clone, Copy)]
enum Tail {
    Below,
    Left,
    Right,
}

/// The tail of the bubble as the page's stylesheet has it: an 8 px square turned 45 degrees, centred on the bubble's outer edge,
/// filled like the bubble (over it, so it is a shade darker where they overlap) and with its two outer sides in the border colour.
fn tail(side: Tail, alert: bool) -> impl IntoElement {
    let border = if alert { BORDER_ALERT } else { BORDER };
    canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            let (cx, cy) = (f32::from(b.center().x), f32::from(b.center().y));
            let r = f32::from(b.size.width) * 0.5;
            let at = |dx: f32, dy: f32| point(px(cx + dx * r), px(cy + dy * r));
            let (top, right, bottom, left) = (at(0.0, -1.0), at(1.0, 0.0), at(0.0, 1.0), at(-1.0, 0.0));
            let mut fill = PathBuilder::fill();
            fill.move_to(top);
            fill.line_to(right);
            fill.line_to(bottom);
            fill.line_to(left);
            fill.close();
            if let Ok(path) = fill.build() {
                window.paint_path(path, rgba(BACKGROUND));
            }
            let mut line = PathBuilder::stroke(px(1.0));
            let outer = match side {
                Tail::Below => [left, bottom, right],
                Tail::Left => [top, left, bottom],
                Tail::Right => [top, right, bottom],
            };
            line.move_to(outer[0]);
            line.line_to(outer[1]);
            line.line_to(outer[2]);
            if let Ok(path) = line.build() {
                window.paint_path(path, rgba(border));
            }
        },
    )
    .absolute()
    .size_full()
}

/// The bubble, anchored as the page's stylesheet had it: centred above the point, or beside it.
fn bubble(b: &brain::BubbleView, fade: f32, box_w: f32, page_h: f32) -> impl IntoElement {
    let border = if b.alert { BORDER_ALERT } else { BORDER };
    let glow = if b.alert { hsla(0.0, 1.0, 0.65, 0.28) } else { hsla(0.07, 0.94, 0.5, 0.18) };
    let body = div()
        .relative()
        .w(px(box_w))
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(rgba(border))
        .bg(rgba(BACKGROUND))
        .text_color(rgb(0xf5ebe0))
        .font_family(FONT)
        .text_size(px(12.0))
        .line_height(relative(1.3))
        .font_weight(FontWeight::SEMIBOLD)
        .shadow(vec![
            BoxShadow { color: hsla(0.0, 0.0, 0.0, 0.45), offset: point(px(0.0), px(6.0)), blur_radius: px(18.0), spread_radius: px(0.0), inset: false },
            BoxShadow { color: glow, offset: point(px(0.0), px(0.0)), blur_radius: px(12.0), spread_radius: px(0.0), inset: false },
        ])
        .child(b.text.clone());
    let (side, room_w) = match b.placement {
        Placement::Above => (Tail::Below, BUBBLE_MAX * 2.0),
        Placement::SideRight => (Tail::Left, BUBBLE_MAX),
        Placement::SideLeft => (Tail::Right, BUBBLE_MAX),
    };
    // The square's centre is on the outer edge, 11.31 across (the diagonal of 8).
    let tail_box = match side {
        Tail::Below => div().absolute().left(relative(0.5)).ml(px(-5.66)).bottom(px(-6.66)).size(px(11.31)).child(tail(side, b.alert)),
        Tail::Left => div().absolute().top(relative(0.5)).mt(px(-5.66)).left(px(-6.66)).size(px(11.31)).child(tail(side, b.alert)),
        Tail::Right => div().absolute().top(relative(0.5)).mt(px(-5.66)).right(px(-6.66)).size(px(11.31)).child(tail(side, b.alert)),
    };
    let body = body.child(tail_box);
    // A little lift as it fades in.
    let lift = (1.0 - fade) * 4.0;
    let room = div().absolute().flex().opacity(fade).w(px(room_w));
    let (left, top) = (b.left, b.top);
    match b.placement {
        Placement::Above => room.left(px(left - room_w / 2.0)).bottom(px(page_h - top - lift)).justify_center().child(body),
        Placement::SideRight => room.left(px(left)).top(px(top - BUBBLE_ROOM_H / 2.0 + lift)).h(px(BUBBLE_ROOM_H)).flex_col().justify_center().items_start().child(body),
        Placement::SideLeft => room.left(px(left - room_w)).top(px(top - BUBBLE_ROOM_H / 2.0 + lift)).h(px(BUBBLE_ROOM_H)).flex_col().justify_center().items_end().child(body),
    }
}

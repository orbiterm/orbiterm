//! What the screens of this crate share: loading states, error texts and pictures drawn from SVG.

use gpui::prelude::*;
use gpui::*;
pub use orbiterm_base::json::{int, is_true as b, list, number as n, opt, string as s};
use orbiterm_base::{dates, i18n, t, tp};
use orbiterm_cloud::xp;
use orbiterm_ui::hand::{self, Looks, Pieces};
use orbiterm_ui::online::{Online, OnlineEvent};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// What a screen shows while it asks the server.
#[derive(Clone)]
pub enum Load<T> {
    Loading,
    Ready(T),
    /// The API's code (`offline`, `rate_limited`...): `error_text` says it in words.
    Failed(String),
}

impl<T> Load<T> {
    pub fn ready(&self) -> Option<&T> {
        match self {
            Load::Ready(t) => Some(t),
            _ => None,
        }
    }
}

/// The words for an API's error code: `errors.<code>` when the catalogs have it, else the generic line.
pub fn error_text(code: &str) -> String {
    text_if(&format!("errors.{code}")).unwrap_or_else(|| t("common.error.generic"))
}

/// A text the catalogs may not have (a badge newer than this app, an unknown error code). Looked up once per language: each
/// look at a missing one is logged.
pub fn text_if(key: &str) -> Option<String> {
    thread_local!(static MISSING: RefCell<HashSet<(&'static str, String)>> = RefCell::default());
    let at = (lang(), key.to_owned());
    if MISSING.with_borrow(|m| m.contains(&at)) {
        return None;
    }
    let count = || tp(key, &[("count", "2")]);
    let found = [t(key), count()].into_iter().find(|s| s != key);
    if found.is_none() {
        MISSING.with_borrow_mut(|m| m.insert(at));
    }
    found
}

pub use orbiterm_ui::person::rank_color;

/// An `#rrggbb` string as a colour.
pub fn hex(s: &str) -> Option<Hsla> {
    orbiterm_base::color::Rgb::parse(s).map(|c| rgb(c.to_u32()).into())
}

/// "#0427".
pub fn tag(tag: i64) -> String {
    xp::tag_text(Some(tag))
}

pub use orbiterm_ui::fmt::tokens_fine as tokens;

/// An ISO date or time as the language writes it ("Nov 5, 2026").
pub fn date_of(iso: &str) -> String {
    let day = iso.get(..10).unwrap_or(iso);
    chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").map(orbiterm_ui::fmt::day_year).unwrap_or_default()
}

/// A moment's day with the month whole: "November 5, 2026", "5 Kasım 2026", or without the year.
pub fn long_date(iso: &str, year: bool) -> String {
    use chrono::Datelike;
    let day = chrono::DateTime::parse_from_rfc3339(iso).map(|d| d.with_timezone(&chrono::Local).date_naive()).or_else(|_| chrono::NaiveDate::parse_from_str(iso.get(..10).unwrap_or(iso), "%Y-%m-%d"));
    let Ok(d) = day else { return String::new() };
    dates::day_text(d.day(), d.month(), year.then(|| d.year()))
}

/// A wait of so many seconds in words: "5 minutes", "40 seconds".
pub fn wait(seconds: f64) -> String {
    let (n, key) = if seconds >= 90.0 { (seconds / 60.0, "cleanupNative.duration.minutes") } else { (seconds, "comments.err.seconds") };
    tp(key, &[("count", &(n.ceil() as i64).to_string())])
}

pub use orbiterm_ui::shape::upper;

/// A catalog text whose `<b>…</b>` parts are bright and `weight`; it wraps as one text.
pub fn rich(html: &str, weight: FontWeight) -> StyledText {
    rich_in(html, weight, orbiterm_ui::c("hi"))
}

pub use orbiterm_ui::shape::tabular;

/// The same with the `<b>` parts in a colour of their own.
pub fn rich_in(html: &str, weight: FontWeight, color: Hsla) -> StyledText {
    let mut text = String::new();
    let mut bold = Vec::new();
    for (i, part) in html.split("<b>").enumerate() {
        let (strong, rest) = part.split_once("</b>").filter(|_| i > 0).unwrap_or(("", part));
        if !strong.is_empty() {
            bold.push((text.len()..text.len() + strong.len(), HighlightStyle { font_weight: Some(weight), color: Some(color), ..Default::default() }));
        }
        text += strong;
        text += rest;
    }
    StyledText::new(text).with_highlights(bold)
}

/// Pictures made from SVG text, by the text and the side in pixels: badge art, flames, QR-like marks. Rendered once.
#[derive(Default)]
struct Rendered(HashMap<(u64, u32), Option<Arc<RenderImage>>>);
impl Global for Rendered {}

/// The SVG as a picture `side` pixels wide (its height follows its aspect ratio), colours kept. None when it can't be read.
/// The SVG must not hold text (no fonts are loaded). Cached by its text.
pub fn svg_picture(svg: &str, side: u32, cx: &mut App) -> Option<Arc<RenderImage>> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    svg.hash(&mut h);
    let key = (h.finish(), side);
    if let Some(found) = cx.default_global::<Rendered>().0.get(&key) {
        return found.clone();
    }
    let made = rasterize(svg, side).map(Arc::new);
    // A page can draw many; the oldest are not tracked: art is small and the set of badge/flame texts is bounded.
    cx.default_global::<Rendered>().0.insert(key, made.clone());
    made
}

fn rasterize(svg: &str, side: u32) -> Option<RenderImage> {
    let tree = resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default()).ok()?;
    let size = tree.size();
    let scale = side as f32 / size.width().max(1.0);
    let (w, h) = ((size.width() * scale).ceil().max(1.0) as u32, (size.height() * scale).ceil().max(1.0) as u32);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h)?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    // It paints with the colours already dimmed by their alpha; a picture has them plain, or what is soft would come out too dark.
    let pixels = pixmap.pixels().iter().flat_map(|p| { let c = p.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }).collect();
    image::RgbaImage::from_raw(w, h, pixels).map(drawable)
}

/// Pixels as something to draw: the windows draw blue first.
pub fn drawable(mut pixels: image::RgbaImage) -> RenderImage {
    for p in pixels.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    RenderImage::new(smallvec::SmallVec::from_elem(image::Frame::new(pixels), 1))
}

/// Picture bytes (PNG, JPEG...) as something to draw, at most `side` pixels on the longer side.
pub fn picture_of(bytes: &[u8], side: u32) -> Option<Arc<RenderImage>> {
    orbiterm_ui::pictures::decode(bytes, side).ok().map(Arc::new)
}

/// A new file in Downloads with what `from` holds, " (2)" and on when the name is taken. Not on the window's thread.
pub fn to_downloads(name: &str, mut from: impl std::io::Read) -> std::io::Result<PathBuf> {
    let dir = orbiterm_base::paths::home().join("Downloads");
    std::fs::create_dir_all(&dir)?;
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    for n in 1..1000 {
        let path = dir.join(if n == 1 { name.to_owned() } else { format!("{stem} ({n}).{ext}") });
        match std::fs::File::create_new(&path) {
            Ok(mut f) => {
                let kept = std::io::copy(&mut from, &mut f);
                if kept.is_err() {
                    let _ = std::fs::remove_file(&path);
                }
                return kept.map(|_| path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// The app's language code ("en", "tr").
pub fn lang() -> &'static str {
    i18n::lang()
}

/// A size written in the pages' CSS pixels (13px text) as em of the app's text.
pub fn u(css_px: f32) -> Rems {
    rems(css_px / 12.5)
}

/// A size written in the pages' CSS rem (16 px).
pub fn r(rem: f32) -> Rems {
    u(rem * 16.0)
}

/// Lettering in the pages' molten gold (`--molten`): pale at the top, orange at the foot. `size` in CSS pixels. A text has one
/// colour here, so it is drawn in slices, each in its own.
/// `tall`: its line's height, `apart`: the space between its letters, both in its own size. `light`: how far down its own light
/// lies and how soft that is (css `filter: drop-shadow`, whose number is the sigma), and how strong.
pub fn molten(text: impl Into<SharedString>, size: f32, (tall, apart): (f32, f32), light: (f32, f32, f32)) -> Div {
    const SLICES: usize = 24;
    const STOPS: [(f32, u32); 4] = [(0.0, 0xfff3cf), (0.3, 0xffd23f), (0.62, 0xff9a1f), (1.0, 0xe2520a)];
    let text = text.into();
    let line = size * tall;
    let color = |at: f32| -> Hsla {
        let i = STOPS.iter().rposition(|s| s.0 <= at).unwrap_or(0).min(STOPS.len() - 2);
        let ((a, from), (b, to)) = (STOPS[i], STOPS[i + 1]);
        let (from, to, k) = (rgb(from), rgb(to), (at - a) / (b - a));
        let mix = |x: f32, y: f32| x + (y - x) * k;
        Rgba { r: mix(from.r, to.r), g: mix(from.g, to.g), b: mix(from.b, to.b), a: 1.0 }.into()
    };
    let slice = line / SLICES as f32;
    // A light that much softer than the letters are high has nothing of their shape any more: a round one with as much light in it.
    let (down, soft, strength) = light;
    let gold = |part: f32| Hsla::from(rgb(0xf88008)).opacity(strength * 0.19 * part);
    let halo = orbiterm_ui::gradient::radial((0.5, 0.5), orbiterm_ui::gradient::Far::Parts(0.5, 0.5), vec![(0.0, gold(1.0)), (0.25, gold(0.86)), (0.5, gold(0.5)), (0.75, gold(0.16)), (1.0, gold(0.0))], 0.0);
    let around = div().absolute().left(u(-2.0 * soft)).right(u(-2.0 * soft)).top(u(down - 2.0 * soft + 0.15 * size)).bottom(u(-down - 2.0 * soft + 0.15 * size));
    div()
        .relative()
        .flex_none()
        .h(u(line))
        .whitespace_nowrap()
        .text_size(u(size))
        .line_height(u(line))
        .child(around.child(halo))
        // Gives the box its width.
        .child(div().text_color(transparent_black()).child(orbiterm_ui::shape::spaced(&text, apart)))
        .children((0..SLICES).map(|i| {
            let top = slice * i as f32;
            let inner = div().absolute().left_0().top(u(-top)).h(u(line)).text_color(color((i as f32 + 0.5) / SLICES as f32)).child(orbiterm_ui::shape::spaced(&text, apart));
            // A little over its share: neither side of an edge that falls inside a pixel would draw it.
            div().absolute().left_0().w_full().top(u(top)).h(u(slice + 0.5)).overflow_hidden().child(inner)
        }))
}

/// The pages' `--bd-ease`: quick at first, then settling. `t` 0 to 1.
pub fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(4)
}

pub use orbiterm_ui::shape::sans;

pub use orbiterm_ui::pictures::shining;

/// A person's picture `size` CSS pixels wide with corners of `radius`; the first letter of the name on `color` until it is there.
pub fn face(url: Option<&str>, name: &str, size: f32, radius: f32, color: Hsla, cx: &mut App) -> Div {
    let picture = url.filter(|u| !u.is_empty()).and_then(|u| orbiterm_ui::pictures::picture(u, (size * 3.0) as u32, cx));
    let base = div().relative().flex_none().size(u(size)).rounded(u(radius)).overflow_hidden();
    match picture {
        Some(p) => base.child(img(p).size_full().rounded(u(radius)).object_fit(ObjectFit::Cover)),
        None => base
            .flex()
            .items_center()
            .justify_center()
            .bg(linear_gradient(135.0, linear_color_stop(color.opacity(0.6), 0.0), linear_color_stop(color.opacity(0.2), 1.0)))
            .text_color(orbiterm_ui::c("hi"))
            .font_family(sans())
            .font_weight(FontWeight::BOLD)
            .text_size(u(15.0))
            .line_height(relative(1.0))
            .as_face(color.opacity(0.8))
            .child(name.trim().chars().next().map_or("?".to_owned(), |l| l.to_uppercase().to_string())),
    }
}

/// The kit's button, for the keyboard and a screen reader too.
pub fn act(id: impl Into<ElementId>, label: impl Into<SharedString>, look: orbiterm_ui::controls::Look) -> Stateful<Div> {
    orbiterm_ui::controls::button(id, label, look).font_family(sans()).role(Role::Button).tab_index(0).focus_visible(|s| s.border_color(orbiterm_ui::c("accent-pale")))
}

/// css `inset 0 <down> 0 <ring> <colour>`: a line round the inside of a box, or a light on its upper edge.
pub fn inner(ring: f32, down: f32, color: Hsla) -> BoxShadow {
    BoxShadow { color, offset: point(px(0.0), px(down)), blur_radius: px(0.0), spread_radius: px(ring), inset: true }
}

/// The shadow under a round button.
pub(crate) fn below(color: Hsla, soft: f32) -> BoxShadow {
    BoxShadow { offset: point(px(0.0), px(6.0)), ..orbiterm_ui::notice::light(color, soft) }
}

/// The line round a button that has the keyboard.
pub(crate) fn around(color: Hsla) -> BoxShadow {
    BoxShadow { spread_radius: px(2.0), ..orbiterm_ui::notice::light(color, 0.0) }
}

/// css `outline: 2px solid <colour>; outline-offset: <off>px`, over the `ground` it lies on.
pub(crate) fn outline(off: f32, color: Hsla, ground: Hsla) -> [BoxShadow; 2] {
    [BoxShadow { spread_radius: px(off + 2.0), ..around(color) }, BoxShadow { spread_radius: px(off), ..around(ground) }]
}

/// What every round button has: its size, its letters.
fn round(id: impl Into<ElementId>, label: SharedString, ink: Hsla) -> Stateful<Div> {
    div()
        .id(id)
        .group("round")
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(u(6.0))
        .h(u(36.0))
        .px(u(14.0))
        .rounded_full()
        .cursor(orbiterm_ui::shape::pointer())
        .role(Role::Button)
        .tab_index(0)
        .aria_label(label.clone())
        .font_family(sans())
        .text_size(u(13.0))
        .line_height(u(18.0))
        .whitespace_nowrap()
        .text_color(ink)
}

/// The orange one while it can't be pressed. css fades the finished button to `opacity: 0.4`, the dark letters with it; here each
/// layer would show the one under it, and the letters would be lost in the orange.
pub fn round_button_off(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    let label = label.into();
    if hand::own() {
        return hand::resting(round(id, label.clone(), orbiterm_ui::c("txt3"))).cursor_default().child(label);
    }
    let ink = orbiterm_ui::c("panel").blend(black().opacity(0.5)).blend(orbiterm_ui::ca("ink", 0.4));
    round(id, label.clone(), ink)
        .px(u(18.0))
        .shadow(vec![below(orbiterm_ui::ca("accent", 0.14), 18.0), inner(0.0, 1.0, white().opacity(0.16))])
        .font_weight(FontWeight::BOLD)
        .bg(orbiterm_ui::down(Hsla::from(rgb(0xff9a2a)).opacity(0.4), orbiterm_ui::ca("accent", 0.4)))
        .cursor_default()
        .child(label)
}

/// The pages' round button (`.bd-glassbtn`), and with `main` the orange one (`.bd-primary`).
pub fn round_button(id: impl Into<ElementId>, icon: Option<&'static str>, label: impl Into<SharedString>, main: bool) -> Stateful<Div> {
    let label = label.into();
    if hand::own() {
        let ink = if main { hand::main_ink() } else { orbiterm_ui::c("txt2") };
        let button = round(id, label.clone(), ink).font_weight(FontWeight::BOLD).gap(u(8.0));
        let icon = icon.map(|i| orbiterm_ui::icon(i, 16.0 / orbiterm_ui::TEXT, ink).group_hover("round", move |s| s.text_color(if main { hand::main_ink_over() } else { hand::on() })).flex_none());
        return if main { button.px(u(18.0)).as_main_key().hover(|s| s.as_main_key_over()) } else { button.as_key().hover(|s| s.as_key_over()) }
            .focus_visible(|s| s.border_color(hand::on()))
            .children(icon)
            .when(!label.is_empty(), |d| d.child(label));
    }
    let ink = orbiterm_ui::c(if main { "ink" } else { "txt" });
    round(id, label.clone(), ink)
        .map(|d| {
            if main {
                let fill = |a: Hsla, b: Hsla| linear_gradient(180.0, linear_color_stop(a, 0.0), linear_color_stop(b, 1.0));
                let light = || vec![below(orbiterm_ui::ca("accent", 0.35), 18.0), inner(0.0, 1.0, white().opacity(0.4))];
                d.gap(u(8.0))
                    .px(u(18.0))
                    .shadow(light())
                    .font_weight(FontWeight::BOLD)
                    .bg(fill(rgb(0xff9a2a).into(), orbiterm_ui::c("accent")))
                    .hover(move |s| s.bg(fill(rgb(0xffad4d).into(), rgb(0xff8a14).into())))
                    .focus_visible(move |s| s.shadow([light(), vec![around(orbiterm_ui::c("hi"))]].concat()))
            } else {
                let light = |ring: f32, top: f32| vec![below(black().opacity(0.35), 20.0), inner(1.0, 0.0, orbiterm_ui::ca("accent", ring)), inner(0.0, 1.0, Hsla::from(rgb(0xffecd6)).opacity(top))];
                d.shadow(light(0.16, 0.13))
                    .font_weight(FontWeight::SEMIBOLD)
                    .bg(orbiterm_ui::ca("glass-top", 0.55))
                    .hover(move |s| s.shadow(light(0.4, 0.2)).text_color(orbiterm_ui::c("hi")))
                    .focus_visible(move |s| s.shadow([light(0.16, 0.13), vec![around(orbiterm_ui::c("accent-soft"))]].concat()).text_color(orbiterm_ui::c("hi")))
            }
        })
        .children(icon.map(|i| orbiterm_ui::icon(i, if main { 1.2 } else { 1.12 }, ink).flex_none()))
        .when(!label.is_empty(), |d| d.child(label))
}

/// Runs `f` for every event of the live line, with its type, for as long as `T` lives. None in a program without a server.
pub fn on_live<T: 'static>(cx: &mut Context<T>, f: impl Fn(&mut T, &str, &Value, &mut Context<T>) + 'static) -> Option<Subscription> {
    let online = Online::global(cx)?;
    Some(cx.subscribe(&online, move |this, _, ev: &OnlineEvent, cx| {
        if let OnlineEvent::Live(v) = ev {
            f(this, v.get("type").and_then(Value::as_str).unwrap_or_default(), v, cx);
        }
    }))
}

/// Seconds on a clock of its own, for what moves by itself.
pub fn clock() -> f32 {
    thread_local!(static START: Instant = Instant::now());
    START.with(|s| s.elapsed().as_secs_f32())
}

/// The views waiting to be drawn again by `tick`.
#[derive(Default)]
struct Ticking(HashSet<EntityId>);
impl Global for Ticking {}

/// Draws the view it stands in again after `ms`. Put it inside what moves by itself (a flame, a gleam): it stops while that is
/// scrolled out of sight, on a hidden tab or in a window behind others, and starts again with the next drawing.
pub fn tick(ms: u64) -> impl IntoElement {
    again(ms, false)
}

/// The same for what main moves with less motion too.
pub fn turning(ms: u64) -> impl IntoElement {
    again(ms, true)
}

fn again(ms: u64, always: bool) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let seen = bounds.intersect(&window.content_mask().bounds);
            // A countdown goes on with less motion, a gleam doesn't.
            if !window.is_window_active() || !always && ms < 1000 && cx.reduce_motion() || seen.size.width <= px(0.0) || seen.size.height <= px(0.0) {
                return;
            }
            let view = window.current_view();
            if cx.default_global::<Ticking>().0.insert(view) {
                cx.spawn(async move |cx| {
                    cx.background_executor().timer(Duration::from_millis(ms)).await;
                    cx.update(|cx| {
                        cx.default_global::<Ticking>().0.remove(&view);
                        cx.notify(view);
                    });
                })
                .detach();
            }
        },
    )
    .absolute()
    .inset_0()
}

/// Keeps the width it is given, in the pages' CSS pixels, and draws the view it stands in again when that changed. Put it in
/// the box to measure, which lays itself out by the last width.
pub fn measure(width: &Rc<Cell<f32>>) -> impl IntoElement {
    let width = width.clone();
    canvas(
        move |bounds, window, cx| {
            let now = (bounds.size.width / u(1.0).to_pixels(window.rem_size())).round();
            if (width.replace(now) - now).abs() > 0.5 {
                let view = window.current_view();
                cx.defer(move |cx| cx.notify(view));
            }
        },
        |_, _, _, _| (),
    )
    .absolute()
    .inset_0()
}

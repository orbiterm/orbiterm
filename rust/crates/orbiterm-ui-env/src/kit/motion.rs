//! How the env pages move: the numbers of `EnvMotion` (Mac) and envkit.css (Windows). Everything rests with reduced motion but the
//! spinner. Frames are asked for only while something is on its way; what goes on for ever is moved by the window itself.
use super::*;
use orbiterm_ui::ease;
use std::time::Instant;

/// A curve and its seconds; for a spring its `response`, as SwiftUI names it.
#[derive(Clone, Copy)]
pub enum Move {
    Out(f32),
    InOut(f32),
    /// `--ev-ease`: fast away, long to stand.
    Glide(f32),
    /// `--ev-drawer`.
    Drawer(f32),
    /// A spring that doesn't swing over.
    Spring(f32),
    /// One that swings a little over (damping .82).
    Pop(f32),
}

impl Move {
    fn seconds(self) -> f32 {
        match self {
            Move::Out(s) | Move::InOut(s) | Move::Glide(s) | Move::Drawer(s) => s,
            Move::Spring(s) | Move::Pop(s) => s * 1.6,
        }
    }

    /// How much of the way is done after `s` seconds.
    fn at(self, s: f32) -> f32 {
        if s >= self.seconds() {
            return 1.0;
        }
        let s = s.max(0.0);
        match self {
            Move::Out(all) => ease::ease_out(s / all),
            Move::InOut(all) => ease::ease_in_out(s / all),
            Move::Glide(all) => ease::bezier(0.22, 1.0, 0.36, 1.0, s / all),
            Move::Drawer(all) => ease::bezier(0.32, 0.72, 0.0, 1.0, s / all),
            Move::Spring(response) => {
                let w = std::f32::consts::TAU / response * s;
                1.0 - (1.0 + w) * (-w).exp()
            }
            Move::Pop(response) => {
                let (w, damp) = (std::f32::consts::TAU / response * s, 0.82_f32);
                let swing = (1.0 - damp * damp).sqrt();
                1.0 - (-damp * w).exp() * ((swing * w).cos() + damp / swing * (swing * w).sin())
            }
        }
    }
}

/// A new pane: it rises a little and fades in (`envRise`, `ev-rise`).
pub fn rise<E: Styled>(pane: E, come: f32) -> E {
    if come < 1.0 { pane.relative().top(r(0.375 * (1.0 - come))).opacity(come) } else { pane }
}

/// `rise` once, `wait` seconds after it first appears.
pub fn risen(id: impl Into<ElementId>, how: Move, wait: f32, pane: impl Styled + IntoElement + 'static) -> Moving {
    moving(id, 1.0, how, |k, _| rise(pane, k).into_any_element()).from(0.0, wait)
}

/// A sheet comes down from under the title bar.
pub fn drop_in(sheet: impl Styled + IntoElement + 'static) -> Moving {
    moving("sheet-in", 1.0, os(Move::Spring(0.32), Move::Drawer(0.3)), |k, _| if k < 1.0 { sheet.top(r(-1.5 * (1.0 - k))).opacity(k).into_any_element() } else { sheet.into_any_element() }).from(0.0, 0.0)
}

type Build = Box<dyn FnOnce(f32, &mut App) -> AnyElement>;

/// An element built from a number on its way to its target.
#[derive(IntoElement)]
pub struct Moving {
    id: ElementId,
    first: f32,
    target: f32,
    how: Move,
    wait: f32,
    jumps: bool,
    build: Build,
}

/// The first time it stands at `target`.
pub fn moving(id: impl Into<ElementId>, target: f32, how: Move, build: impl FnOnce(f32, &mut App) -> AnyElement + 'static) -> Moving {
    Moving { id: id.into(), first: target, target, how, wait: 0.0, jumps: false, build: Box::new(build) }
}

/// `moving` between off and on, on the Mac: main's Windows pages are written anew at a change, so there it jumps.
pub fn turning_on(id: impl Into<ElementId>, on: bool, how: Move, build: impl FnOnce(f32, &mut App) -> AnyElement + 'static) -> Moving {
    Moving { jumps: cfg!(windows), ..moving(id, f32::from(u8::from(on)), how, build) }
}

impl Moving {
    /// The first time it comes from there, after `wait` seconds.
    pub fn from(mut self, first: f32, wait: f32) -> Self {
        (self.first, self.wait) = (first, wait);
        self
    }
}

struct Way {
    from: f32,
    to: f32,
    since: Instant,
    wait: f32,
}

impl RenderOnce for Moving {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Moving { id, first, target, how, wait, jumps, build } = self;
        let still = jumps || cx.reduce_motion();
        let way = window.use_keyed_state(id, cx, |_, _| Way { from: first, to: target, since: Instant::now(), wait });
        let (value, moves) = way.update(cx, |way, _| {
            if still {
                (way.from, way.to) = (target, target);
                return (target, false);
            }
            let s = way.since.elapsed().as_secs_f32() - way.wait;
            let now = way.from + (way.to - way.from) * how.at(s);
            if way.to != target {
                *way = Way { from: now, to: target, since: Instant::now(), wait: 0.0 };
                return (now, true);
            }
            (now, way.from != way.to && s < how.seconds())
        });
        if moves {
            window.request_animation_frame();
        }
        build(value, cx)
    }
}

/// An element built from how far it has come since `key` changed, 0 to 1. The first time it stands at 1.
#[derive(IntoElement)]
pub struct Anew<K: PartialEq + 'static> {
    id: ElementId,
    key: K,
    how: Move,
    first: bool,
    build: Build,
}

pub fn anew<K: PartialEq + 'static>(id: impl Into<ElementId>, key: K, how: Move, build: impl FnOnce(f32, &mut App) -> AnyElement + 'static) -> Anew<K> {
    Anew { id: id.into(), key, how, first: false, build: Box::new(build) }
}

impl<K: PartialEq + 'static> Anew<K> {
    /// The first time it comes too.
    pub fn at_first(mut self, on: bool) -> Self {
        self.first = on;
        self
    }
}

impl<K: PartialEq + 'static> RenderOnce for Anew<K> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Anew { id, key, how, first, build } = self;
        let last = window.use_keyed_state(id, cx, |_, _| (None::<K>, None::<Instant>));
        let since = last.update(cx, |(was, since), _| {
            if was.as_ref() != Some(&key) {
                *since = (was.replace(key).is_some() || first).then(Instant::now);
            }
            *since
        });
        let s = since.filter(|_| !cx.reduce_motion()).map_or(f32::MAX, |at| at.elapsed().as_secs_f32());
        if s < how.seconds() {
            window.request_animation_frame();
        }
        build(how.at(s), cx)
    }
}

/// How what is folded in comes to be seen.
#[derive(Clone, Copy, PartialEq)]
pub enum Opens {
    /// It comes out from under what is above it, and goes back there.
    Slides,
    /// It is uncovered where it stands, and covered again.
    Stands,
    /// It rises as a new pane does; it goes at once, and its room closes up.
    Rises,
}

/// What opens and closes under something (an inline question, a file's names): its room grows and it fades in, on the Mac.
#[derive(IntoElement)]
pub struct Fold {
    id: ElementId,
    open: bool,
    how: Move,
    opens: Opens,
    inside: Box<dyn FnOnce(&mut App) -> AnyElement>,
}

/// `inside` is asked for while any of it shows.
pub fn fold(id: impl Into<ElementId>, open: bool, how: Move, opens: Opens, inside: impl FnOnce(&mut App) -> AnyElement + 'static) -> Fold {
    Fold { id: id.into(), open, how, opens, inside: Box::new(inside) }
}

impl RenderOnce for Fold {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Fold { id, open, how, opens, inside } = self;
        let tall = window.use_keyed_state(ElementId::NamedChild(std::sync::Arc::new(id.clone()), "tall".into()), cx, |_, _| px(0.0));
        turning_on(id, open, how, move |k, cx| {
            if k <= 0.0 && !open {
                return div().into_any_element();
            }
            let high = *tall.read(cx) * k;
            if !open && opens == Opens::Rises {
                return div().flex_none().h(high).into_any_element();
            }
            let inside = inside(cx);
            let mark = canvas(move |b, _, cx| tall.update(cx, |t, _| *t = b.size.height), |_, (), _, _| ()).absolute().inset_0();
            if k >= 1.0 {
                return div().relative().child(inside).child(mark).into_any_element();
            }
            let inside = div().absolute().left_0().right_0().opacity(k).child(inside).child(mark);
            let inside = match opens {
                Opens::Slides => inside.bottom_0(),
                Opens::Stands => inside.top_0(),
                Opens::Rises => inside.top(r(0.375 * (1.0 - k))),
            };
            div().relative().flex_none().overflow_hidden().h(high).child(inside).into_any_element()
        })
    }
}

/// The rows of a list as they come and go: one that left fades out to the right while the rows below close up, a new one fades in
/// where they make room.
pub struct Leaving<T> {
    list: String,
    rows: Vec<T>,
    gone: Vec<(usize, T, Instant)>,
    come: Vec<(String, Instant)>,
}

impl<T> Default for Leaving<T> {
    fn default() -> Self {
        Leaving { list: String::new(), rows: Vec::new(), gone: Vec::new(), come: Vec::new() }
    }
}

/// How a row stands: how much of it is there, 0 to 1, and whether it is on its way out.
#[derive(Clone, Copy)]
pub struct Stands {
    there: f32,
    leaves: bool,
}

const GONE: Move = Move::Out(0.22);

impl<T: Clone> Leaving<T> {
    /// `now`: the rows of `list`, `key` tells them apart.
    pub fn rows(&mut self, list: &str, now: &[T], key: impl Fn(&T) -> String, window: &Window, cx: &App) -> Vec<(T, Stands)> {
        let at = Instant::now();
        if self.list != list || cfg!(windows) || cx.reduce_motion() {
            (self.list, self.gone, self.come) = (list.to_owned(), Vec::new(), Vec::new());
        } else {
            let (was, is): (Vec<String>, Vec<String>) = (self.rows.iter().map(&key).collect(), now.iter().map(&key).collect());
            self.gone.extend(self.rows.iter().enumerate().filter(|(i, _)| !is.contains(&was[*i])).map(|(i, row)| (i, row.clone(), at)));
            self.come.extend(is.iter().filter(|k| !was.contains(k)).map(|k| (k.clone(), at)));
            self.gone.retain(|(_, row, at)| at.elapsed().as_secs_f32() < GONE.seconds() && !is.contains(&key(row)));
            self.come.retain(|(k, at)| at.elapsed().as_secs_f32() < GONE.seconds() && is.contains(k));
        }
        self.rows = now.to_vec();
        if !self.gone.is_empty() || !self.come.is_empty() {
            window.request_animation_frame();
        }
        let way = |at: &Instant| GONE.at(at.elapsed().as_secs_f32());
        let there = |row: &T| self.come.iter().find(|(k, _)| *k == key(row)).map_or(1.0, |(_, at)| way(at));
        let mut out: Vec<(T, Stands)> = now.iter().map(|row| (row.clone(), Stands { there: there(row), leaves: false })).collect();
        for (i, row, at) in &self.gone {
            out.insert((*i).min(out.len()), (row.clone(), Stands { there: 1.0 - way(at), leaves: true }));
        }
        out
    }
}

/// A row that comes or leaves, `high` rem tall when it stands.
pub fn leaves(row: AnyElement, how: Stands, high: f32) -> AnyElement {
    let k = how.there;
    if k >= 1.0 {
        return row;
    }
    let aside = if how.leaves { 0.5 * (1.0 - k) } else { 0.0 };
    div().overflow_hidden().h(r(high * k)).child(div().relative().left(r(aside)).opacity(k).child(row)).into_any_element()
}

/// What lies behind a row while the pointer is on it, coming and going in 0.12 s. The row is `relative` and has it as its first child.
#[derive(IntoElement)]
pub struct Under {
    color: Hsla,
    corner: f32,
    edge: Option<Hsla>,
}

pub fn under(color: Hsla, corner: f32) -> Under {
    Under { color: hand::either(color, hand::touch(0.0)), corner, edge: None }
}

impl Under {
    /// A row with an edge of 1 px gets this on it as well.
    pub fn edge(mut self, color: Hsla) -> Self {
        self.edge = (!hand::own()).then_some(color);
        self
    }
}

/// What has to lie on `from` for it to look like `to`, the same colour more strongly.
pub fn more(from: Hsla, to: Hsla) -> Hsla {
    Hsla { a: 1.0 - (1.0 - to.a) / (1.0 - from.a), ..to }
}

impl RenderOnce for Under {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let over = window.use_keyed_state("under", cx, |_, _| false);
        let on = f32::from(u8::from(*over.read(cx)));
        moving("under-light", on, Move::Out(0.12), move |k, _| {
            div()
                .id("under-box")
                .absolute()
                .inset_0()
                .rounded(r(self.corner))
                .when(k > 0.0, |d| d.bg(self.color.opacity(k)))
                .when_some(self.edge.filter(|_| k > 0.0), |d, edge| {
                    d.child(div().absolute().top(px(-1.0)).bottom(px(-1.0)).left(px(-1.0)).right(px(-1.0)).rounded(r(self.corner + 0.0625)).border_1().border_color(edge.opacity(k)))
                })
                .on_hover(move |on, _, cx| {
                    over.update(cx, |o, cx| {
                        *o = *on;
                        cx.notify();
                    })
                })
                .into_any_element()
        })
    }
}

/// A light that runs through a box from left to right, once in `ms`, two colours one after the other in it. The window moves it by
/// itself; the box is `relative` and cuts it off.
#[derive(IntoElement)]
pub struct Light {
    ms: u64,
    parts: Vec<(&'static str, Hsla)>,
}

macro_rules! light {
    ($stops:literal) => {
        concat!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 10"><defs><linearGradient id="l">"##, $stops, r##"</linearGradient></defs><rect width="100" height="10" fill="url(#l)"/></svg>"##)
    };
}

/// The one along the sheet's top edge: clear, soft, pale, clear.
pub fn beam() -> Light {
    const SOFT: &str = light!(r#"<stop offset="0" stop-opacity="0"/><stop offset=".333"/><stop offset=".667"/><stop offset=".667" stop-opacity="0"/>"#);
    const PALE: &str = light!(r#"<stop offset=".333" stop-opacity="0"/><stop offset=".667"/><stop offset="1" stop-opacity="0"/>"#);
    Light { ms: 1200, parts: vec![(SOFT, c("accent-soft")), (PALE, c("accent-pale"))] }
}

/// Windows' one on the bar of how far it is.
pub fn glint() -> Light {
    const WHITE: &str = light!(r#"<stop offset="0" stop-opacity="0"/><stop offset=".5"/><stop offset="1" stop-opacity="0"/>"#);
    Light { ms: 1100, parts: vec![(WHITE, white().opacity(0.35))] }
}

impl RenderOnce for Light {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let still = cx.reduce_motion();
        if still && cfg!(windows) {
            return Empty.into_any_element();
        }
        canvas(
            move |b, window, cx| {
                let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
                // It is drawn 100 x 10 and stretched to the box, about its middle.
                let pose = |at: f32| Transformation::scale(size(w / 100.0, h / 10.0)).with_translation(point(px((2.0 * at - 0.5) * w - 50.0), px(h / 2.0 - 5.0)));
                let run = TimedTransformation::new(Duration::from_millis(self.ms)).from(pose(0.0)).to(pose(1.0)).with_max_fps(60.0);
                let mut light = div()
                    .relative()
                    .size_full()
                    .overflow_hidden()
                    .children(self.parts.iter().map(|(art, color)| {
                        let part = svg().data(art.as_bytes()).absolute().top_0().left_0().w(px(100.0)).h(px(10.0)).text_color(*color);
                        if still { part.with_transformation(pose(0.5)) } else { part.with_timed_transformation(run) }
                    }))
                    .into_any_element();
                light.prepaint_as_root(b.origin, b.size.map(AvailableSpace::Definite), window, cx);
                light
            },
            |_, mut light, window, cx| light.paint(window, cx),
        )
        .absolute()
        .inset_0()
        .size_full()
        .into_any_element()
    }
}

/// The ember on a share's ring, an orbit `w` rem wide: once round in 9 s, in 1.4 s while it syncs, from the left end over the top. With
/// reduced motion it rests there on the Mac; Windows leaves it out.
#[derive(IntoElement)]
pub struct Ember {
    pub w: f32,
    pub fast: bool,
}

impl RenderOnce for Ember {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if cfg!(windows) && cx.reduce_motion() {
            return Empty.into_any_element();
        }
        let k = f32::from(r(self.w / 176.0).to_pixels(window.rem_size()));
        let (ms, fps) = if self.fast { (1400, 60.0) } else { (9000, 30.0) };
        let lap = TimedTransformation::new(Duration::from_millis(ms)).round_ellipse(px(78.0 * k), px(42.0 * k)).with_max_fps(fps);
        let part = move |art: String, size: f32, color: Hsla| {
            svg().data(art.as_bytes()).absolute().left(px(10.0 * k - size / 2.0)).top(px(56.0 * k - size / 2.0)).size(px(size)).text_color(color).with_timed_transformation(lap)
        };
        let dot = 2.6 * k;
        // CALayer's shadow of 4 points; css's two drop-shadows, their lengths in the picture's own units.
        let glows: Vec<(f32, f32)> = if hand::own() { Vec::new() } else if cfg!(windows) { vec![(8.0 * k, 0.8), (3.0 * k, 1.0)] } else { vec![(4.0, 1.0)] };
        div()
            .absolute()
            .inset_0()
            .children(glows.into_iter().map(|(blur, alpha)| part(glow_of(dot, blur), blur * 6.0 + dot * 2.0, ca("accent", alpha))))
            .child(part(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><circle cx="5" cy="5" r="5"/></svg>"##.to_owned(), dot * 2.0, hand::either(c("accent-pale"), c("amber"))))
            // GPUI layers what overlaps, and only knows the ember where its lap begins: with this all round it (too faint to be seen)
            // the seats lie over it everywhere.
            .child(div().absolute().inset_0().bg(black().opacity(0.001)))
            .into_any_element()
    }
}

/// The shadow of a dot this wide (its half), blurred by a Gaussian of deviation `blur`, as a picture that is `blur * 6 + dot * 2` wide.
fn glow_of(dot: f32, blur: f32) -> String {
    let (half, wide) = (blur * 3.0 + dot, 2.0 * (blur * blur + dot * dot / 4.0));
    let middle = 1.0 - (-dot * dot / (2.0 * blur * blur)).exp();
    let stops: String = (0..=12)
        .map(|i| {
            let at = i as f32 / 12.0;
            let alpha = if i == 12 { 0.0 } else { middle * (-(at * half).powi(2) / wide).exp() };
            format!(r#"<stop offset="{at:.4}" stop-opacity="{alpha:.4}"/>"#)
        })
        .collect();
    format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><defs><radialGradient id="g">{stops}</radialGradient></defs><circle cx="50" cy="50" r="50" fill="url(#g)"/></svg>"##)
}

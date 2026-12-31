//! Orbited, the season's story (the year's Wrap; wrapped.js, OrbitedVideo.swift): whether the server sent one, its video, and
//! how it is reached. Nothing opens by itself: a card on the dashboard until the story was watched once (`EntryCard`), then an
//! icon on the activity bar (`EntryIcon`). The story itself is `story`.

use crate::card;
use crate::common::{self, r, u};
use crate::orbited_sky::{Heat, ORBIT, SUN, heat, mix, on_orbit, planet, sky, typed_sky};
use crate::story::{self, Film, Given, Story};
use crate::slides;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{prefs, t, tp};
use orbiterm_cloud::client::Client;
use orbiterm_cloud::orbs::{self, Wrapped, WrappedVideo};
use orbiterm_cloud::{orbited as files, updates};
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::online::{self, Online};
use orbiterm_ui::{c, ca, ease, gradient, layer, line, mono, shape, tip};
use serde_json::Value;
use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Entry {
    None,
    Card,
    Icon,
}

struct Live {
    /// The answer as it came: the story reads it whole.
    raw: Value,
    w: Wrapped,
    /// Whether the server has a story of its own to play.
    story: bool,
}

/// The way to the season's story, for the whole app.
pub struct Orbited {
    live: Option<Live>,
    /// The video that is here and whole. One from before stays until a newer one is.
    film: Option<Film>,
    /// The video being fetched, by its hash.
    fetching: Option<(String, Task<()>)>,
    entry: Entry,
    /// The story is open: the card stays until it closes.
    open: bool,
    /// Watched, and the account doesn't know yet: the season, the video's version, the send it belongs to.
    untold: Option<(String, Option<i64>, Option<String>)>,
    /// When the card came for the first time.
    came: Option<Instant>,
    /// When the icon took the card's place: it is lit for a while.
    fresh: Option<Instant>,
    /// Where the card's light was last, in the window.
    light: Rc<Cell<Point<Pixels>>>,
    _asking: Option<Task<()>>,
    _calm: Option<Task<()>>,
    _live: Option<Subscription>,
}

struct Current(Entity<Orbited>);
impl Global for Current {}

fn orbited(cx: &mut App) -> Entity<Orbited> {
    if let Some(o) = cx.try_global::<Current>() {
        return o.0.clone();
    }
    let o = cx.new(Orbited::new);
    cx.set_global(Current(o.clone()));
    o
}

impl Orbited {
    fn new(cx: &mut Context<Self>) -> Self {
        let live = common::on_live(cx, |me: &mut Self, kind, _, cx| match kind {
            "wrapped_live" | "hello" => me.check(cx),
            "account" => {
                me.untold = None;
                me.check(cx);
            }
            _ => {}
        });
        let mut me = Orbited {
            live: None,
            film: None,
            fetching: None,
            entry: Entry::None,
            open: false,
            untold: None,
            came: None,
            fresh: None,
            light: Rc::default(),
            _asking: None,
            _calm: None,
            _live: live,
        };
        me.check(cx);
        me
    }

    /// Asks whether there is a story. Any error, a 404 of an older API included, means there is none.
    fn check(&mut self, cx: &mut Context<Self>) {
        let task = online::ask(cx, |c| c.get::<Value>("v1/wrapped"));
        self._asking = Some(cx.spawn(async move |this, cx| {
            let got = task.await.ok();
            let _ = this.update(cx, |me, cx| me.take(got, cx));
        }));
    }

    fn take(&mut self, got: Option<Value>, cx: &mut Context<Self>) {
        self.live = got.and_then(|mut raw| {
            let mut w: Wrapped = serde_json::from_value(raw.clone()).ok().filter(|w: &Wrapped| w.live)?;
            w.data = w.data.filter(Value::is_object);
            // An offer that can't be downloaded is none.
            w.video = w.video.filter(|v| files::offer_ok(&w.season, v));
            if w.video.is_none() {
                raw["video"] = Value::Null;
            }
            if let (Some(v), true) = (&w.video, w.watched) {
                w.watched_version = w.watched_version.max(Some(v.version));
            }
            let story = w.story.as_ref().is_some_and(|s| story::story_allowed(&s.url));
            (w.data.is_some() || w.video.is_some()).then_some(Live { raw, w, story })
        });
        match &self.live {
            Some(live) => {
                let w = &live.w;
                // What the account wasn't told goes again while it still says not watched, unless it was sent anew.
                if let Some((season, version, sent)) = self.untold.take()
                    && (&season, &sent) == (&w.season, &w.sent_at)
                    && !(w.watched || version.is_some_and(|v| w.watched_version >= Some(v)))
                {
                    self.tell(season, version, sent, cx);
                }
                self.fetch(cx);
            }
            None => (self.film, self.fetching) = (None, None),
        }
        self.settle(cx);
    }

    /// The version of the video that plays, or that is on its way.
    fn version(&self) -> i64 {
        let offered = || self.live.as_ref()?.w.video.as_ref().map(|v| v.version);
        self.film.as_ref().map(|f| f.version).or_else(offered).unwrap_or(0)
    }

    fn settle(&mut self, cx: &mut Context<Self>) {
        if self.open {
            return;
        }
        let version = self.version();
        self.entry = match &self.live {
            // Something to play: the server's story, the video once it is here, or the numbers for the app's own.
            Some(l) if (l.story && l.w.data.is_some()) || if l.w.video.is_some() { self.film.is_some() } else { l.w.data.is_some() } => {
                if orbs::is_watched(&l.w, version, |key| prefs::bool(key, false)) { Entry::Icon } else { Entry::Card }
            }
            _ => Entry::None,
        };
        if self.entry == Entry::Card {
            self.came.get_or_insert_with(Instant::now);
        }
        cx.notify();
    }

    fn watched(&mut self, cx: &mut Context<Self>) {
        let version = self.version();
        let Some(Live { w, .. }) = &mut self.live else { return };
        let sent = w.sent_at.as_deref().and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok()).map_or(0, |d| d.timestamp_millis());
        let suffix = if sent != 0 { format!(".s{sent}") } else { String::new() };
        let version = w.video.is_some().then_some(version);
        prefs::set(&format!("orbited.opened.{}{}{suffix}", w.season, version.map(|v| format!(".v{v}")).unwrap_or_default()), true);
        w.watched = true;
        w.watched_version = w.watched_version.max(version);
        let (season, sent) = (w.season.clone(), w.sent_at.clone());
        self.tell(season, version, sent, cx);
        self.settle(cx);
    }

    /// Tells the account; what didn't go through is told again at the next look.
    fn tell(&mut self, season: String, version: Option<i64>, sent: Option<String>, cx: &mut Context<Self>) {
        self.untold = Some((season.clone(), version, sent));
        let task = online::ask(cx, move |c| orbs::mark_watched(c, &season, version));
        cx.spawn(async move |this, cx| {
            if task.await.is_ok() {
                let _ = this.update(cx, |me, _| me.untold = None);
            }
        })
        .detach();
    }

    fn closed(&mut self, cx: &mut Context<Self>) {
        self.open = false;
        let before = self.entry;
        self.settle(cx);
        if (before, self.entry) == (Entry::Card, Entry::Icon) {
            self.fresh = Some(Instant::now());
            // Lit until it is touched, or for as long as wrapped.js keeps it.
            self._calm = Some(cx.spawn(async move |this, cx| {
                for wait in [FLIGHT, COACH, Duration::from_secs(14)] {
                    cx.background_executor().timer(wait).await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                }
                let _ = this.update(cx, |me, cx| me.calm(cx));
            }));
        }
    }

    /// The card folds away while its light flies to the icon: for how long now.
    fn folding(&self, cx: &App) -> Option<f32> {
        let since = self.fresh.filter(|_| self.entry == Entry::Icon && !cx.reduce_motion())?.elapsed();
        (since < FOLD).then(|| since.as_secs_f32())
    }

    fn calm(&mut self, cx: &mut Context<Self>) {
        if self.fresh.take().is_some() {
            cx.notify();
        }
    }

    // ---------- the video ----------

    /// Downloads the video the server offers, unless it is here: its size and hash are checked, and a try that failed goes again
    /// after 30 s, 2 and 10 minutes.
    fn fetch(&mut self, cx: &mut Context<Self>) {
        let Some(v) = self.live.as_ref().and_then(|l| l.w.video.clone()) else {
            (self.film, self.fetching) = (None, None);
            return;
        };
        if let Some(film) = self.film.as_mut().filter(|f| f.sha == v.sha256) {
            film.version = v.version;
            return;
        }
        if self.fetching.as_ref().is_some_and(|f| f.0 == v.sha256) {
            return;
        }
        let sha = v.sha256.clone();
        let task = cx.spawn(async move |this, cx| {
            for wait in std::iter::once(Duration::ZERO).chain(files::RETRY) {
                cx.background_executor().timer(wait).await;
                // The address lasts an hour: each try takes the last one.
                let Ok(Some(task)) = this.update(cx, |me, cx| {
                    let w = &me.live.as_ref()?.w;
                    let (season, v) = (w.season.clone(), w.video.clone()?);
                    Some(online::ask(cx, move |c| Ok(files::ready(&v).map_or_else(|| files::download(c, &season, &v, &mut |_| {}), Ok).map(|path| (path, v)))))
                }) else {
                    return;
                };
                match task.await {
                    Ok(Ok((path, v))) => {
                        let poster = path.with_extension("png");
                        let film = Film { sha: v.sha256.clone(), version: v.version, path, poster };
                        let _ = this.update(cx, |me, cx| {
                            me.film = Some(film);
                            me.fetching = None;
                            me.settle(cx);
                            keep_poster(v, cx);
                        });
                        return;
                    }
                    Ok(Err(e)) => tracing::warn!("the season's video: {e:?}"),
                    Err(e) => tracing::warn!("the season's video: {e:?}"),
                }
            }
            let _ = this.update(cx, |me, _| me.fetching = None);
        });
        self.fetching = Some((sha, task));
    }
}

/// The video's share picture beside it (its address lasts an hour, "Save image" may come days later); older videos go.
fn keep_poster(v: WrappedVideo, cx: &App) {
    online::ask(cx, move |c| {
        files::tidy(Some(&v.sha256));
        let path = files::video_path(&v.sha256).with_extension("png");
        if let (Some(url), false) = (&v.poster_url, path.is_file()) {
            fetch_poster(c, url, &path);
        }
        Ok(())
    })
    .detach();
}

/// A PNG from where the videos come from. Not on the window's thread.
pub(crate) fn fetch_poster(c: &Client, url: &str, path: &Path) -> bool {
    use std::io::Read;
    if !files::url_allowed(url) {
        return false;
    }
    let part = path.with_extension("part");
    let png = |p: &Path| {
        let mut head = [0; 4];
        std::fs::File::open(p).and_then(|mut f| f.read_exact(&mut head)).is_ok() && head == *b"\x89PNG"
    };
    let ok = updates::download(c, url, &part, files::POSTER_MAX_BYTES, &mut |_| {}).is_ok() && png(&part) && std::fs::rename(&part, path).is_ok();
    if !ok {
        let _ = std::fs::remove_file(&part);
    }
    ok
}

/// The story was started: from now on it is watched, on this computer and on the account.
pub(crate) fn watched(cx: &mut App) {
    orbited(cx).update(cx, |o, cx| o.watched(cx));
}

pub(crate) fn closed(cx: &mut App) {
    orbited(cx).update(cx, |o, cx| o.closed(cx));
}

/// Plays the season's story, if there is one.
pub fn open(window: &mut Window, cx: &mut App) {
    let o = orbited(cx);
    let me = o.read(cx);
    let Some(live) = me.live.as_ref().filter(|_| !me.open && me.entry != Entry::None) else { return };
    let season = live.w.season.clone();
    if !story::available() {
        match &live.w.data {
            Some(data) => slides::open(season, &data.clone(), window, cx),
            None => layer::toast_error(t("system.webview.missing"), cx),
        }
        return;
    }
    let name = Online::global(cx).and_then(|on| on.read(cx).state.hacker_name.clone()).unwrap_or_default();
    let given = Given { season, name, wrapped: live.raw.clone(), film: me.film.clone() };
    o.update(cx, |o, _| o.open = true);
    let view = cx.new(|cx| Story::new(given, window, cx));
    layer::sheet_bare(view, window, cx);
}

// ---------------------------------------------------------------------------------------------------------------------
// How it is reached

/// The light's way from the card to the bar; how long the word beside the icon stays.
const FLIGHT: Duration = Duration::from_millis(760);
const COACH: Duration = Duration::from_secs(6);
/// The card folding away.
const FOLD: Duration = Duration::from_millis(440);

const PLAY: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 10"><path fill="#000" d="M1.2.5 8.3 4.6a.46.46 0 0 1 0 .8L1.2 9.5A.47.47 0 0 1 .5 9.1V.9a.47.47 0 0 1 .7-.4z"/></svg>"##;
const ICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12.2" r="5.5"/><path d="M5.2 12.34A10.4 4-30 0 0 2.99 17.4 10.4 4-30 0 0 21.01 7 10.4 4-30 0 0 15.52 6.38"/></svg>"##;

/// "10 cards · 2 min": the video's own, or the story's cards this account has (wrapped.js `buildCards`).
fn subline(w: &Wrapped) -> String {
    let (count, seconds) = match (&w.video, &w.data) {
        (Some(v), _) => (v.chapters.len(), v.duration_ms as f64 / 1000.0),
        (None, Some(d)) => {
            let shots = &d["attacks"];
            let some = [
                (d["topModel"].is_object(), 11.0),
                (common::n(d, "tokens") > 0.0, 9.0),
                (!common::list(d, "weeks").is_empty() && !d["bestPlace"].is_null(), 9.0),
                (common::int(shots, "fired") + common::int(shots, "received") > 0, 9.5),
            ];
            some.iter().filter(|c| c.0).fold((6, 51.0), |(n, s), c| (n + 1, s + c.1))
        }
        _ => (0, 0.0),
    };
    if count == 0 || seconds <= 0.0 {
        return String::new();
    }
    tp("orbited.card.sub", &[("count", &count.to_string()), ("min", &format!("{:.0}", (seconds / 60.0).ceil().max(1.0)))])
}

/// The card on the dashboard, right under "research": put it there and leave it, it draws nothing when there is nothing to
/// watch. It brings its own height, not the space around it.
pub struct EntryCard {
    width: Rc<Cell<f32>>,
    _again: Subscription,
}

impl EntryCard {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let o = orbited(cx);
        EntryCard { width: Rc::default(), _again: cx.observe(&o, |_, _, cx| cx.notify()) }
    }

    /// Whether there is a card now, for the space around it.
    pub fn shown(cx: &mut App) -> bool {
        let o = orbited(cx);
        let o = o.read(cx);
        o.entry == Entry::Card || o.folding(cx).is_some()
    }

    fn action(small: bool) -> Div {
        let accent = c("accent");
        if hand::own() {
            let key = div().flex().flex_none().items_center().gap(u(6.0)).h(r(if small { 1.625 } else { 1.75 })).px(r(0.6875)).border_1().border_color(transparent_black()).whitespace_nowrap();
            let key = key.text_color(accent).text_size(r(0.78125)).font_weight(FontWeight::BOLD).as_key().group_hover("orbited", |s| s.text_color(hand::on()));
            return key.child(orbiterm_ui::icon(PLAY, 8.0 / 12.5, accent)).child(t("orbited.card.watch"));
        }
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(u(if small { 5.0 } else { 6.0 }))
            .h(r(if small { 1.625 } else { 1.75 }))
            .pl(r(if small { 0.5 } else { 0.6875 }))
            .pr(r(if small { 0.625 } else { 0.8125 }))
            .rounded_full()
            .bg(linear_gradient(180.0, linear_color_stop(mix(accent, 0.76, white()), 0.0), linear_color_stop(accent, 1.0)))
            .text_color(c("ink"))
            .text_size(r(if small { 0.75 } else { 0.8125 }))
            .font_weight(FontWeight::BOLD)
            .whitespace_nowrap()
            .shadow(vec![common::inner(0.0, 1.0, white().opacity(0.38)), BoxShadow { color: accent.opacity(0.4), offset: point(px(0.0), px(2.0)), blur_radius: px(10.0), spread_radius: px(0.0), inset: false }])
            .child(svg().data(PLAY.as_bytes()).w(r(0.5625)).h(r(0.625)).text_color(c("ink")))
            .child(t("orbited.card.watch"))
    }

    /// You on the orbit, one lap in 18 seconds: a bright head and what trails behind it.
    fn you(scale: f32) -> impl Iterator<Item = Div> {
        let Heat { hot, warm, .. } = if hand::own() { Heat { hot: c("sky"), warm: c("sky"), deep: c("sky") } } else { heat() };
        let gone = 0.09 + common::clock() / 18.0;
        let dot = move |back: f32, r: f32, color: Hsla| {
            let share = (gone - back).rem_euclid(1.0);
            let (x, y) = on_orbit(share, SUN, ORBIT, 14.0);
            // The far half of the orbit is behind the sun.
            (share < 0.5 || (x - SUN.0).hypot(y - SUN.1) > 64.0)
                .then(|| div().absolute().right(u((328.0 - x - r) * scale)).top(u((y - r) * scale)).size(u(2.0 * r * scale)).rounded_full().bg(color))
        };
        let tail = (1..12).map(move |i| dot(i as f32 * 0.0045, 1.7 * (1.0 - i as f32 / 12.0), hot.opacity(0.5 * (1.0 - i as f32 / 12.0))));
        let head = if hand::own() { [None, dot(0.0, 5.0, c("hi"))] } else { [dot(0.0, 4.6, warm.opacity(0.46)), dot(0.0, 2.1, hot)] };
        tail.chain(head).flatten()
    }
}

/// How far the card has come after `since` seconds: its room, itself, its sun, the light that runs over it (each 0..1).
struct Arriving {
    room: f32,
    card: f32,
    sun: f32,
    shine: f32,
}

impl Arriving {
    const LASTS: f32 = 1.3;

    fn at(since: f32) -> Arriving {
        let part = |from: f32, long: f32| ((since - from) / long).clamp(0.0, 1.0);
        let slow = |t: f32| ease::bezier(0.22, 1.0, 0.36, 1.0, t);
        // SwiftUI's `.smooth`.
        let spring = |t: f32| 1.0 - (1.0 + 8.6 * t) * (-8.6 * t).exp();
        Arriving { room: spring(part(0.0, 0.46)), card: slow(part(0.08, 0.42)), sun: slow(part(0.1, 1.1)), shine: ease::ease_out(part(0.4, 0.9)) }
    }

    /// Going again.
    fn folding(since: f32) -> Arriving {
        let room = 1.0 - ease::bezier(0.22, 1.0, 0.36, 1.0, ((since - 0.1) / 0.34).clamp(0.0, 1.0));
        Arriving { room, card: 1.0 - ease::ease_in((since / 0.2).min(1.0)), sun: 1.0, shine: 1.0 }
    }

    /// The light across the card, from its left to its right.
    fn light(&self) -> Option<Div> {
        let half = |from: f32, a: f32, b: f32| div().absolute().top_0().h_full().left(relative(from)).w(relative(0.12)).bg(linear_gradient(90.0, linear_color_stop(white().opacity(a), 0.0), linear_color_stop(white().opacity(b), 1.0)));
        let at = self.shine * 2.2 - 1.1;
        (self.shine > 0.0 && self.shine < 1.0 && !hand::own()).then(|| div().absolute().inset_0().child(half(at + 0.38, 0.0, 0.14)).child(half(at + 0.5, 0.14, 0.0)))
    }
}

/// The title in lines about as long as each other (`text-wrap: balance`), none wider than `room`.
fn balanced(text: &str, room: f32, wide: impl Fn(&str) -> f32) -> Vec<String> {
    let fill = |room: f32| {
        let mut lines: Vec<String> = Vec::new();
        for word in text.split_whitespace() {
            match lines.last_mut().filter(|l| wide(&format!("{l} {word}")) <= room) {
                Some(line) => *line = format!("{line} {word}"),
                None => lines.push(word.to_owned()),
            }
        }
        lines
    };
    let most = fill(room).len();
    let (mut low, mut high) = (0.0, room);
    for _ in 0..8 {
        let middle = (low + high) / 2.0;
        if fill(middle).len() > most { low = middle } else { high = middle }
    }
    fill(high)
}

/// The title of the card in its own face, `size` rem big.
fn title(text: &str, size: f32, room: Option<f32>, window: &Window, cx: &App) -> Div {
    if hand::own() {
        return div().when_some(room, |d, room| d.max_w(r(room))).text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(r(0.875)).line_height(r(1.1875)).child(text.to_owned());
    }
    const APART: f32 = -0.018;
    let family = card::title_font(cx);
    let rem = window.rem_size();
    let big = r(size).to_pixels(rem);
    let bold = Font { weight: FontWeight::BOLD, ..font(family) };
    let wide = |s: &str| {
        let run = TextRun { len: s.len(), font: bold.clone(), color: white(), background_color: None, underline: None, strikethrough: None };
        let line = window.text_system().shape_line(s.to_owned().into(), big, &[run], None);
        (line.width() + big * APART * s.chars().count() as f32).as_f32()
    };
    let lines = room.map_or_else(|| vec![text.to_owned()], |most| balanced(text, r(most).to_pixels(rem).as_f32(), wide));
    div().flex().flex_col().font_family(family).font_weight(FontWeight::BOLD).text_size(big).line_height(relative(1.15)).children(lines.iter().map(|l| shape::spaced(l, APART)))
}

impl Render for EntryCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let o = orbited(cx);
        let o = o.read(cx);
        let folding = o.folding(cx);
        let Some(live) = o.live.as_ref().filter(|_| o.entry == Entry::Card || folding.is_some()) else { return div() };
        let (season, sub, light) = (live.w.season.clone(), subline(&live.w), o.light.clone());
        let came = if cx.reduce_motion() { None } else { o.came.map(|c| c.elapsed().as_secs_f32()).filter(|s| *s < Arriving::LASTS) };
        let moving = folding.map(Arriving::folding).or(came.map(Arriving::at));
        let words = tp("orbited.card.ready", &[("season", &season)]);
        let width = self.width.get();
        let view = window.viewport_size();
        let line = width < 272.0 || (view.height <= px(800.0) && view.width >= px(921.0));
        let wide = !line && width >= 480.0;
        let high = if line { 3.25 } else if wide { 6.5 } else { 7.5 };
        let accent = c("accent");
        let edge = hand::either(accent.opacity(0.42), orbiterm_ui::line());
        let card = div()
            .id("orbited-card")
            .role(Role::Button)
            .aria_label(words.clone())
            .tab_index(0)
            .relative()
            .w_full()
            .h(r(high))
            .overflow_hidden()
            .rounded(r(0.625))
            .border_1()
            .border_color(edge)
            .font_family(common::sans())
            .text_color(c("txt"))
            .cursor_pointer()
            .transition(orbiterm_ui::motion::ms(140).only(&[Fading::Border, Fading::Shadow]).calm())
            .group("orbited")
            .hover(move |s| if hand::own() { s.border_color(hand::on()).bg(hand::touch(1.0)) } else { s.border_color(accent).shadow(vec![BoxShadow { color: accent.opacity(0.16), offset: point(px(0.0), px(6.0)), blur_radius: px(20.0), spread_radius: px(0.0), inset: false }]) })
            .focus_visible(|s| s.border_color(c("hi")))
            .on_click(|_, window, cx| open(window, cx))
            .when(!hand::own(), |d| d.child(ground()));
        let card = if line { Self::in_a_line(card, &words, cx) } else { Self::whole(card, &season, title(&words, if wide { 1.375 } else { 1.0625 }, (!wide).then_some(11.25), window, cx), sub, (high, wide), moving.as_ref().map_or(1.0, |m| m.sun), cx) };
        // Where the light flies from when the icon takes over.
        let spot = canvas(move |b, _, _| light.set(point(b.right() - b.size.height * 0.5, b.top() + b.size.height * 0.6)), |_, _, _, _| ()).absolute().inset_0();
        let card = card.when(folding.is_none(), |d| d.child(spot));
        let out = div().relative().w_full();
        let Some(m) = moving else { return out.child(card).child(common::measure(&self.width)) };
        window.request_animation_frame();
        let lift = if folding.is_some() { 0.0 } else { 0.375 * (1.0 - m.card) };
        out.h(r(high * m.room)).overflow_hidden().child(card.opacity(m.card).top(r(lift)).children(m.light())).child(common::measure(&self.width))
    }
}

/// What the card stands on: the night, going over into the panels' colour.
fn ground() -> Div {
    let (night, panel) = (mix(c("bg"), 0.88, c("accent")), c("panel"));
    gradient::ground(100.0, &[(night, 0.0), (mix(night, 0.55, panel), 0.62), (panel, 1.0)], r(0.5625))
}

impl EntryCard {
    /// Where there is little room.
    fn in_a_line(card: Stateful<Div>, words: &str, cx: &mut App) -> Stateful<Div> {
        let art = common::svg_picture(&planet(), 96, cx);
        card.flex()
            .items_center()
            .gap(r(0.4375))
            .pl(r(0.5))
            .pr(r(0.5625))
            .children(art.map(|p| img(p).relative().flex_none().size(r(1.75))))
            .child(div().relative().flex_1().min_w_0().font_family(if hand::own() { mono() } else { card::title_font(cx).into() }).font_weight(FontWeight::BOLD).text_size(r(0.8125)).line_height(r(0.975)).line_clamp(2).when(hand::own(), |d| d.text_color(c("hi"))).child(words.to_owned()))
            .child(Self::action(true).relative())
    }

    /// The window on the season; `sun`: how far it has risen.
    fn whole(card: Stateful<Div>, season: &str, title: Div, sub: String, (high, wide): (f32, bool), sun: f32, cx: &mut App) -> Stateful<Div> {
        let scale = high * 16.0 / 114.0;
        let art = if hand::own() { common::svg_picture(&typed_sky(6.0 / scale), (656.0 * scale).round() as u32, cx) } else { common::svg_picture(&sky(), 984, cx) };
        let (apart, big) = hand::either((0.14, 0.625), if hand::blocks() { (0.14, 0.6875) } else { (0.04, 0.6875) });
        let head = shape::spaced(&format!("ORBITED · {season}"), apart).text_color(hand::heading(c("accent"))).font_family(mono()).font_weight(FontWeight::BOLD).text_size(r(big)).line_height(r(big));
        card.flex()
            .flex_col()
            .justify_center()
            .items_start()
            .pl(r(if wide { 1.125 } else { 0.875 }))
            .pr(r(0.875))
            .children(art.map(|p| img(p).absolute().right_0().top(r(1.75 * (1.0 - sun))).h_full().w(u(328.0 * scale)).opacity(0.2 + 0.8 * sun).object_fit(ObjectFit::Fill).rounded_tr(r(0.55)).rounded_br(r(0.55))))
            .children((sun >= 1.0).then(|| Self::you(scale)).into_iter().flatten())
            .child(head.relative())
            .child(title.relative().mt(r(0.4375)))
            .child(div().relative().flex().items_center().gap(r(0.5625)).mt(r(0.625)).child(Self::action(false)).child(div().whitespace_nowrap().text_color(c("txt3")).font_weight(FontWeight::MEDIUM).text_size(r(0.6875)).child(sub)))
            .child(common::tick(66))
    }
}

/// The icon on the activity bar, right under the bell: put it there and leave it, it draws nothing while there is no story or
/// it wasn't watched yet.
pub struct EntryIcon {
    /// The pointer came over it: the moon runs a lap.
    lap: usize,
    middle: Rc<Cell<Point<Pixels>>>,
    _again: Subscription,
}

impl EntryIcon {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let o = orbited(cx);
        EntryIcon { lap: 0, middle: Rc::default(), _again: cx.observe(&o, |_, _, cx| cx.notify()) }
    }

    pub fn shown(cx: &mut App) -> bool {
        orbited(cx).read(cx).entry == Entry::Icon
    }

    /// The moon after `share` of a lap from where it rests; behind the planet it is out of sight.
    fn moon(share: f32, color: Hsla) -> Div {
        if hand::own() {
            // Always lit, in its place.
            return div().absolute().left(px(21.0)).top(px(-2.0)).size(px(6.0)).bg(color);
        }
        const PX: f32 = 26.0 / 24.0;
        let (x, y) = on_orbit(0.5 + share, (12.0, 12.2), (10.4, 4.0), -30.0);
        let hidden = (0.11..0.39).contains(&share.rem_euclid(1.0));
        div().absolute().left(px((x - 2.8) * PX)).top(px((y - 2.8) * PX)).size(px(5.6 * PX)).rounded_full().border(px(0.8 * PX)).border_color(c("panel")).bg(color).when(hidden, |d| d.opacity(0.0))
    }

    /// The card's light on its way here, five lights in an arc, and then the word that says where the story went.
    fn arrival(&self, since: Duration, from: Point<Pixels>, still: bool) -> Option<AnyElement> {
        let middle = self.middle.clone();
        if since < FLIGHT {
            if still {
                return None;
            }
            let Heat { hot, warm, .. } = if hand::own() { Heat { hot: c("amber"), warm: c("amber"), deep: c("amber") } } else { heat() };
            let lights = (0..5).map(move |i| {
                let middle = middle.clone();
                let size = hand::either(10.0, 8.0) * (1.0 - i as f32 * 0.17);
                div()
                    .absolute()
                    .rounded_full()
                    .bg(hot)
                    .shadow(vec![BoxShadow { color: warm, offset: Point::default(), blur_radius: px(8.0), spread_radius: px(2.0), inset: false }])
                    .size(px(size))
                    .with_animation(("orbited-light", i as usize), Animation::new(FLIGHT + Duration::from_millis(i * 34)).with_easing(ease_in_out), move |d, k| {
                        let to = middle.get();
                        let top = point(from.x + (to.x - from.x) * 0.45, from.y.min(to.y) - px(70.0));
                        // A curve that leaves upward and falls to the bar.
                        let at = |a: Pixels, b: Pixels, c: Pixels| a * ((1.0 - k) * (1.0 - k)) + b * (2.0 * k * (1.0 - k)) + c * (k * k);
                        d.left(at(from.x, top.x, to.x) - px(size / 2.0)).top(at(from.y, top.y, to.y) - px(size / 2.0)).opacity((k * 8.0).min(1.0) * (1.0 - i as f32 * 0.2))
                    })
            });
            // Over everything, counted from the window's corner.
            return Some(deferred(anchored().position(Point::default()).child(div().relative().size(px(1.0)).children(lights))).with_priority(3).into_any_element());
        }
        (since < FLIGHT + COACH).then(|| {
            let word = div()
                .absolute()
                .left(px(48.0))
                .top(px(3.0))
                .h(px(30.0))
                .flex()
                .items_center()
                .px(r(0.75))
                .rounded(r(0.5))
                .border_1()
                .border_color(c("accent").opacity(0.42))
                .bg(c("panel"))
                .shadow_lg()
                .font_family(common::sans())
                .text_color(c("txt2"))
                .text_size(r(0.75))
                .whitespace_nowrap()
                .when(hand::own(), |d| d.text_size(r(0.78125)).shadow(Vec::new()).as_sheet(line()))
                .child(common::rich(&t("orbited.coach"), if hand::own() { FontWeight::BOLD } else { FontWeight::SEMIBOLD }));
            deferred(word).with_priority(3).into_any_element()
        })
    }
}

/// The planet on the bar.
fn planet_icon(lit: bool) -> Svg {
    if hand::own() {
        let icon = orbiterm_ui::icon(ICON, 24.0 / 12.5, if lit { hand::on() } else { c("txt3") });
        return icon.absolute().left(px(1.0)).top(px(1.0)).size(px(24.0)).group_hover("orbited-open", |s| s.text_color(hand::on()));
    }
    svg().data(ICON.as_bytes()).size_full().text_color(if lit { heat().warm } else { c("txt3") })
}

impl Render for EntryIcon {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let o = orbited(cx);
        let me = o.read(cx);
        let (Entry::Icon, Some(live)) = (me.entry, &me.live) else { return div().into_any_element() };
        let season = live.w.season.clone();
        let (fresh, from) = (me.fresh.map(|f| f.elapsed()), me.light.get());
        let still = cx.reduce_motion();
        let lit = fresh.is_some();
        // Out of sight until its light has landed.
        let landed = still || fresh.is_none_or(|f| f >= FLIGHT);
        let moon = if hand::own() {
            Self::moon(0.0, c(if lit { "amber" } else { "accent" })).into_any_element()
        } else if lit && landed && !still {
            Self::moon(common::clock() / 3.2, heat().hot).into_any_element()
        } else if self.lap > 0 && !still {
            let lap = Animation::new(Duration::from_secs(1));
            div().absolute().inset_0().with_animation(("orbited-lap", self.lap), lap, |d, k| d.child(Self::moon(k, heat().warm))).into_any_element()
        } else {
            Self::moon(0.0, c("accent")).into_any_element()
        };
        let middle = self.middle.clone();
        let cell = div()
            .id("orbited-open")
            .role(Role::Button)
            .aria_label(tp("orbited.icon.label", &[("season", &season)]))
            .tooltip(tip(tp("orbited.icon.title", &[("season", &season)])))
            .tab_index(0)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(36.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(transparent_black())
            .cursor_pointer()
            .when(lit && !hand::own(), |d| d.rounded_full().bg(ca("accent", 0.14)).shadow(vec![BoxShadow { color: ca("accent", 0.4), offset: Point::default(), blur_radius: px(12.0), spread_radius: px(1.0), inset: false }]))
            .group("orbited-open")
            .hover(|s| if hand::own() { s } else { s.bg(ca("accent", 0.1)) })
            .focus_visible(|s| s.border_color(if hand::own() { hand::on() } else { c("accent") }))
            .on_hover(cx.listener(|me, over: &bool, _, cx| {
                // The next look begins at rest.
                me.lap = if *over { me.lap + 1 } else { 0 };
                orbited(cx).update(cx, |o, cx| o.calm(cx));
                cx.notify();
            }))
            .on_click(|_, window, cx| {
                orbited(cx).update(cx, |o, cx| o.calm(cx));
                open(window, cx);
            })
            .child(div().relative().size(px(26.0)).child(planet_icon(lit)).child(moon))
            .child(canvas(move |b, _, _| middle.set(b.center()), |_, _, _, _| ()).absolute().inset_0())
            .when(!landed, |d| d.opacity(0.0));
        div()
            .relative()
            .child(cell)
            .children(fresh.and_then(|since| self.arrival(since, from, still)))
            .when(lit && landed && !still, |d| d.child(common::tick(50)))
            .into_any_element()
    }
}

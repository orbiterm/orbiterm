//! Share your week: the sheet with the card's picture (`card.rs`) and its three buttons, Copy image, Post on X and Save image,
//! and the same card inside the inbox's "Your week is final". Ports share-card.js and share-card.css.

use crate::common::{self, Load, r, u, upper};
use orbiterm_ui::gradient::{Far, radial};
use crate::leaderboard::{glass, part};
use crate::{badge_art, card, mine};
use gpui::prelude::*;
use gpui::*;
use gpui_base::FocusTrapElement;
use image::RgbaImage;
use orbiterm_base::{i18n, now_ms, t, tp};
use orbiterm_cloud::account::{self, AccountInfo};
use orbiterm_cloud::leaderboard::{self, BoardQuery};
use orbiterm_cloud::xp;
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::shape::pointer;
use orbiterm_ui::{self as ui, c, ca, icon, layer, online, pictures, tip};
use serde_json::Value;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// What the card shows (share-card.js `data`).
#[derive(Clone, Debug, Default)]
pub struct CardData {
    /// The week's Monday, `YYYY-MM-DD`.
    pub key: String,
    pub live: bool,
    /// A past week that is written down.
    pub is_final: bool,
    pub anon: bool,
    pub level: i64,
    pub rank_name: String,
    pub rc: (u8, u8, u8),
    /// A better place than any earlier week's.
    pub best: bool,
    pub week_label: String,
    pub week_range: String,
    pub last: bool,
    /// Your place and how many are on the board; None: not ranked, the card shows the level.
    pub rank: Option<(i64, i64)>,
    pub name: String,
    pub tag: String,
    pub fire: i64,
    /// Seconds for each day, Monday first; None for days to come.
    pub days: Option<Vec<Option<i64>>>,
    pub today: i64,
    /// This week's seconds; None when you keep your hours to yourself.
    pub hours: Option<i64>,
    pub total_hours: i64,
    pub offline: bool,
    /// Which moment of the fire the picture shows, in seconds.
    pub moment: f32,
    pub art: Art,
}

/// The pictures on the card, as PNG.
#[derive(Clone, Default)]
pub struct Art {
    pub avatar: Option<Arc<Vec<u8>>>,
    /// Up to three, each with its rim's colour.
    pub badges: Vec<((u8, u8, u8), Option<Arc<Vec<u8>>>)>,
}

impl std::fmt::Debug for Art {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Art({}, {})", self.avatar.is_some(), self.badges.len())
    }
}

impl CardData {
    /// The text "Post on X" puts in the post.
    fn caption(&self) -> String {
        let line = match self.rank {
            Some((pos, total)) => {
                let n = tp("profile.share.cap.place", &[("pos", &i18n::grouped(pos)), ("total", &i18n::grouped(total))]);
                if self.live {
                    tp("profile.share.cap.live", &[("n", &n)]) + if self.fire > 0 { " 🔥" } else { "" }
                } else {
                    tp(if self.last { "profile.share.cap.finishedLast" } else { "profile.share.cap.finishedWeek" }, &[("n", &n), ("date", &common::long_date(&self.key, false))])
                }
            }
            None => tp("profile.share.cap.level", &[("level", &self.level.to_string()), ("rank", &self.rank_name)]),
        };
        let dur = |s: i64| card::dur_parts(s).iter().map(|(n, u)| format!("{n}{u}")).collect::<Vec<_>>().join(" ");
        let hours = match self.hours {
            None => String::new(),
            Some(h) if h >= 60 => format!("\n{}", tp("profile.share.cap.hours", &[("dur", &dur(h))])),
            Some(_) => format!("\n{}", tp("profile.share.cap.hoursAll", &[("dur", &dur(self.total_hours))])),
        };
        format!("{line}{hours}\n\nhttps://orbiterm.dev/?ref=card")
    }

    fn file_name(&self) -> String {
        format!("orbiterm-week-{}.png", self.key)
    }
}

// ---------- the data ----------

fn date(day: &str) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()
}

/// Monday of this week, `YYYY-MM-DD`.
fn local_monday() -> String {
    leaderboard::week_start(chrono::Local::now().date_naive()).format("%Y-%m-%d").to_string()
}

fn add_days(start: &str, n: i64) -> String {
    date(start).map(|d| (d + chrono::Duration::days(n)).format("%Y-%m-%d").to_string()).unwrap_or_default()
}

fn seconds(days: &[Value]) -> Vec<Option<i64>> {
    days.iter().map(|v| v.as_f64().map(|f| f as i64)).collect()
}

/// Monday to Sunday from the API's rolling seven days, ending on `end`: days to come are None. And which one is today.
fn live_days(days: &[Value], end: Option<&str>) -> (Vec<Option<i64>>, i64) {
    use chrono::Datelike;
    let since = end.and_then(date).map_or(7, |d| d.weekday().number_from_monday() as usize);
    let all = seconds(days);
    let mut out = all[all.len().saturating_sub(since)..].to_vec();
    out.resize(7, None);
    (out, since as i64 - 1)
}

/// What the card takes from this computer's own state.
#[derive(Clone, Default)]
struct Me {
    name: String,
    tag: i64,
    level: i64,
    total: i64,
    show_hours: bool,
    listed: Option<bool>,
    account: Option<AccountInfo>,
}

fn me_now(cx: &mut App) -> Me {
    let account = mine::mine(cx).read(cx).account.clone();
    let Some(on) = online::Online::global(cx) else { return Me { show_hours: true, account, ..Default::default() } };
    let s = &on.read(cx).state;
    let x = s.xp.clone().unwrap_or_default();
    Me { name: s.hacker_name.clone().unwrap_or_default(), tag: s.tag.unwrap_or(0), level: x.level, total: x.total, show_hours: x.show || s.xp.is_none(), listed: x.board, account }
}

/// The numbers of a card, and where its pictures are.
struct Found {
    d: CardData,
    avatar: Option<String>,
    /// Your badges for it: the one you display first, then the higher tier, then the rarer.
    badges: Vec<(String, i64)>,
}

/// Asks the server for all of it, for the week from Monday `week`. Blocks: not on the window's thread.
fn fetch(client: Option<&orbiterm_cloud::Client>, week: &str, me: &Me) -> Found {
    let weeks = client.and_then(|c| leaderboard::weeks(c, "xp", false).ok());
    let cur = weeks.as_ref().and_then(|w| common::opt(w, "current")).unwrap_or_else(local_monday);
    let live = week >= cur.as_str();
    let start = if live { cur.clone() } else { week.to_owned() };
    let last = start == add_days(&cur, -7);
    let query = BoardQuery { all_time: false, friends: false, week: (!live).then(|| start.clone()) };
    let board = client.and_then(|c| leaderboard::board(c, &query).ok());
    let row = board.as_ref().and_then(|b| b.me.clone()).filter(|m| common::int(m, "pos") > 0);
    let level = row.as_ref().map(|m| common::int(m, "level")).filter(|l| *l > 0).unwrap_or(me.level.max(1));
    let rank = xp::rank(level);
    // Offline there is no row to say it: your own setting (listed on the board or not) does.
    let anon = row.as_ref().map_or(me.listed == Some(false), |m| common::b(m, "anon"));
    let days = row.as_ref().and_then(|m| m.get("days")?.as_array());
    let (days, today) = match days {
        Some(a) if live => {
            let (d, t) = live_days(a, row.as_ref().and_then(|m| common::opt(m, "daysEnd")).as_deref());
            (Some(d), t)
        }
        Some(a) => (Some(seconds(&a[..a.len().min(7)])), -1),
        None => (None, -1),
    };
    // Record: a better place than any earlier final week's, once there are two to beat.
    let finals: Vec<i64> = weeks.iter().flat_map(|w| common::list(w, "weeks")).filter(|w| common::b(w, "final") && common::int(w, "place") > 0 && common::s(w, "week") < start).map(|w| common::int(w, "place")).collect();
    let pos = row.as_ref().map(|m| common::int(m, "pos"));
    let best = finals.len() >= 2 && pos.is_some_and(|p| finals.iter().all(|f| p < *f));
    let (name, tag) = match &row {
        Some(m) if me.name.is_empty() => (common::s(m, "name"), common::int(m, "tag")),
        _ => (me.name.clone(), me.tag),
    };
    let day = |iso: &str| date(iso).map(ui::fmt::day).unwrap_or_default();
    let label = match &row {
        None => t("profile.share.allTime"),
        Some(_) if live => t("profile.share.thisWeek"),
        Some(_) if last => t("profile.share.lastWeek"),
        Some(_) => tp("profile.share.weekOf", &[("date", &day(&start))]),
    };
    let range = match (date(&start), date(&add_days(&start, 6))) {
        (Some(a), Some(b)) if row.is_some() && (live || last) => upper(&ui::fmt::range(a, b)),
        _ => String::new(),
    };
    let account = me.account.clone().or_else(|| client.and_then(|c| account::get(c).ok())).filter(|a| a.signed_in);
    let badges = account.as_ref().and(client).and_then(|c| orbiterm_cloud::badges::mine(c).ok()).map(|v| {
        let shown = common::s(&v, "featured");
        let mut earned: Vec<_> = common::list(&v, "badges").iter().filter(|b| common::int(b, "tier") > 0).collect();
        let rare = |b: &Value| b.get("rare").and_then(Value::as_f64).unwrap_or(100.0);
        earned.sort_by(|a, b| (common::s(b, "id") == shown).cmp(&(common::s(a, "id") == shown)).then(common::int(b, "tier").cmp(&common::int(a, "tier"))).then(rare(a).total_cmp(&rare(b))));
        earned.iter().take(3).map(|b| (common::s(b, "id"), common::int(b, "tier"))).collect::<Vec<_>>()
    });
    Found {
        avatar: account.and_then(|a| a.avatar).filter(|a| !anon && !a.is_empty()),
        badges: badges.unwrap_or_default(),
        d: CardData {
            live: live || row.is_none(),
            is_final: !live && board.as_ref().is_some_and(|b| b.is_final != Some(false)),
            anon,
            level,
            rank_name: rank.name(),
            rc: rank.color,
            best,
            week_label: upper(&label),
            week_range: range,
            last,
            rank: pos.map(|p| (p, board.as_ref().map_or(0, |b| b.total).max(p))),
            name,
            tag: xp::tag_text(Some(tag)),
            fire: row.as_ref().filter(|_| live).map_or(0, |m| common::int(m, "fire")),
            hours: me.show_hours.then(|| days.iter().flatten().flatten().sum()),
            days,
            today,
            total_hours: me.total,
            offline: row.is_none() && board.is_none(),
            moment: 7.0 + (now_ms() % 40_000.0) as f32 / 1000.0,
            key: start,
            art: Art::default(),
        },
    }
}

// ---------- the picture and what is done with it ----------

/// A picture the window can draw, as PNG.
fn png_of(p: &RenderImage) -> Option<Arc<Vec<u8>>> {
    let size = p.size(0);
    let mut bytes = p.as_bytes(0)?.to_vec();
    for px in bytes.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    card::png(&RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, bytes)?).map(Arc::new)
}

/// A card that is drawn.
struct Made {
    d: CardData,
    png: Arc<Vec<u8>>,
    shown: Arc<RenderImage>,
}

#[derive(Clone, PartialEq)]
enum Hint {
    None,
    Copied,
    Posted,
    Saved(String),
    SaveFail,
}

/// Pixels across of the picture as it is shown: the sheet's 352 points on a sharp screen.
const SHOWN: u32 = 704;
/// How long the card waits for your picture and your badges' before it is drawn without them.
const PATIENCE: Duration = Duration::from_secs(5);

/// One week's card with its buttons, in the sheet or (`inbox`: its picture alone, `Acts` has the buttons) in the inbox's page.
struct ShareCard {
    inbox: bool,
    /// Last week, this week: set when the picture can switch.
    weeks: Option<[String; 2]>,
    start: String,
    /// The numbers are here, the pictures on them may still come.
    found: Option<Found>,
    made: Load<Rc<Made>>,
    kept: HashMap<String, Rc<Made>>,
    hint: Hint,
    seq: usize,
    focus: FocusHandle,
}

impl ShareCard {
    fn new(week: Option<String>, inbox: bool, cx: &mut Context<Self>) -> Self {
        cx.on_release(|me, cx| {
            for m in me.kept.values() {
                cx.drop_image(m.shown.clone(), None);
            }
        })
        .detach();
        let mut me = ShareCard { inbox, weeks: None, start: String::new(), found: None, made: Load::Loading, kept: HashMap::new(), hint: Hint::None, seq: 0, focus: cx.focus_handle() };
        match week {
            Some(w) => me.paint(w, cx),
            None => me.choose(cx),
        }
        me
    }

    /// Last week | This week when last week has your place; opens on last week on Mondays and Tuesdays, by the clock the weeks
    /// are cut on (Istanbul's).
    fn choose(&mut self, cx: &mut Context<Self>) {
        let task = online::ask(cx, |c| leaderboard::weeks(c, "xp", false));
        cx.spawn(async move |this, cx| {
            let got = task.await.ok();
            let _ = this.update(cx, |me, cx| {
                use chrono::{Datelike, FixedOffset, Utc, Weekday};
                let cur = got.as_ref().and_then(|w| common::opt(w, "current")).unwrap_or_else(local_monday);
                let last = add_days(&cur, -7);
                let placed = got.iter().flat_map(|w| common::list(w, "weeks")).any(|w| common::s(w, "week") == last && common::int(w, "place") > 0);
                let early = FixedOffset::east_opt(3 * 3600).is_some_and(|tz| matches!(Utc::now().with_timezone(&tz).weekday(), Weekday::Mon | Weekday::Tue));
                me.weeks = placed.then(|| [last.clone(), cur.clone()]);
                me.paint(if placed && early { last } else { cur }, cx);
            });
        })
        .detach();
    }

    fn paint(&mut self, week: String, cx: &mut Context<Self>) {
        self.seq += 1;
        (self.start, self.hint, self.found) = (week.clone(), Hint::None, None);
        cx.notify();
        if let Some(made) = self.kept.get(&week) {
            self.made = Load::Ready(made.clone());
            return;
        }
        self.made = Load::Loading;
        let (seq, me) = (self.seq, me_now(cx));
        let client = online::Online::global(cx).map(|o| o.read(cx).cloud.client().clone());
        let task = cx.background_spawn(async move { fetch(client.as_ref(), &week, &me) });
        cx.spawn(async move |this, cx| {
            let found = task.await;
            let mine = this.update(cx, |me, cx| {
                if me.seq == seq {
                    me.found = Some(found);
                    me.gather(false, cx);
                }
            });
            if mine.is_err() {
                return;
            }
            cx.background_executor().timer(PATIENCE).await;
            let _ = this.update(cx, |me, cx| {
                if me.seq == seq {
                    me.gather(true, cx);
                }
            });
        })
        .detach();
    }

    /// Draws the card once the pictures on it are here, or (`now`) with the ones that are. The window is drawn again when a
    /// picture arrives, which asks this again.
    fn gather(&mut self, now: bool, cx: &mut Context<Self>) {
        let Some(found) = &self.found else { return };
        let avatar = found.avatar.as_ref().map(|url| pictures::picture(url, 272, cx));
        let badges: Vec<_> = found.badges.iter().map(|(id, tier)| (badge_art::glow(id, *tier), badge_art::art(id, *tier, 104, false, cx), badge_art::pictured(id, *tier))).collect();
        let coming = matches!(avatar, Some(None)) || badges.iter().any(|(_, (_, drawn), pictured)| *drawn && *pictured);
        if coming && !now {
            return;
        }
        let Some(found) = self.found.take() else { return };
        let (seq, look, mut d) = (self.seq, card::Palette::now(), found.d);
        let avatar = avatar.flatten();
        let task = cx.background_spawn(async move {
            d.art.avatar = avatar.and_then(|p| png_of(&p));
            let byte = |v: f32| (v * 255.0).round() as u8;
            d.art.badges = badges
                .into_iter()
                .map(|(rim, (p, _), _)| {
                    let rim = Rgba::from(rim);
                    ((byte(rim.r), byte(rim.g), byte(rim.b)), p.and_then(|p| png_of(&p)))
                })
                .collect();
            let full = card::paint(&d, &look)?;
            let small = image::imageops::resize(&full, SHOWN, SHOWN * card::H / card::W, image::imageops::FilterType::Triangle);
            let shown = Arc::new(common::drawable(small));
            Some(Made { d, png: Arc::new(card::png(&full)?), shown })
        });
        cx.spawn(async move |this, cx| {
            let made = task.await;
            let _ = this.update(cx, |me, cx| {
                if me.seq != seq {
                    return;
                }
                me.made = match made.map(Rc::new) {
                    Some(m) => {
                        me.kept.insert(me.start.clone(), m.clone());
                        Load::Ready(m)
                    }
                    None => Load::Failed("make".into()),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn copy(&mut self, post: bool, cx: &mut Context<Self>) {
        let Some(m) = self.made.ready() else { return };
        cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, m.png.as_ref().clone())));
        if post {
            let url = url::Url::parse_with_params("https://x.com/intent/tweet", [("text", m.d.caption())]);
            // A moment to read that the picture is on the clipboard before the browser comes in front.
            cx.spawn(async move |_, cx| {
                cx.background_executor().timer(Duration::from_millis(600)).await;
                if let Ok(url) = url {
                    cx.update(|cx| cx.open_url(url.as_str()));
                }
            })
            .detach();
        }
        self.hint = if post { Hint::Posted } else { Hint::Copied };
        cx.notify();
    }

    /// A new file in Downloads, " (2)" and on if the name is taken.
    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(m) = self.made.ready() else { return };
        let (name, png, seq) = (m.d.file_name(), m.png.clone(), self.seq);
        let task = cx.background_spawn(async move { common::to_downloads(&name, png.as_slice()) });
        cx.spawn(async move |this, cx| {
            let done = task.await;
            let _ = this.update(cx, |me, cx| {
                if me.seq != seq {
                    return;
                }
                me.hint = match done {
                    Ok(path) => Hint::Saved(path.to_string_lossy().into_owned()),
                    Err(e) => {
                        tracing::warn!("the share card could not be saved: {e}");
                        Hint::SaveFail
                    }
                };
                cx.notify();
            });
        })
        .detach();
    }

    // ---------- how it looks ----------

    fn picture(&self, width: f32, cx: &App) -> Stateful<Div> {
        let ring = BoxShadow { spread_radius: px(1.0), ..ui::notice::light(if self.inbox { ca("amber", 0.35) } else { ca("accent", 0.24) }, 0.0) };
        let mut lights = vec![BoxShadow { offset: point(px(0.0), px(16.0)), ..ui::notice::light(black().opacity(0.55), 40.0) }, ring];
        if self.inbox {
            lights.push(ui::notice::light(ca("amber", 0.1), 48.0));
        }
        if hand::own() {
            lights = vec![BoxShadow { spread_radius: px(1.0), ..ui::notice::light(ui::line(), 0.0) }];
        }
        let frame = div().id("card").relative().flex_none().w(r(width)).h(r(width * 1.25)).overflow_hidden().rounded(r(1.0)).bg(if hand::own() { transparent_black() } else { c("bg") }).shadow(lights);
        match &self.made {
            Load::Ready(m) => {
                let light = svg().data(LIGHT.as_bytes()).absolute().top_0().w_full().h_full().text_color(rgb(0xfff4e6));
                let sweep = Animation::new(Duration::from_millis(1150)).with_easing(|k| ui::ease::ease_out(((k * 1150.0 - 250.0) / 900.0).max(0.0)));
                frame
                    .role(Role::Image)
                    .aria_label(t("profile.share.title"))
                    .child(img(m.shown.clone()).size_full().rounded(r(1.0)))
                    // One warm light crosses the picture when it lands.
                    .when(!cx.reduce_motion() && !hand::own(), |d| d.child(light.with_animation(("light", self.seq), sweep, |d, k| d.left(relative(-1.1 + 2.2 * k)))))
            }
            // The ground it will stand on, typed in dots.
            Load::Loading if hand::own() => frame.child(hand::paper().size_full()),
            Load::Loading => frame.child(crate::board_rank::skeleton(cx).size_full().rounded(r(1.0)).opacity(0.5)),
            Load::Failed(_) => frame,
        }
    }

    fn acts(&self, cx: &mut Context<Self>) -> Div {
        let copied = self.hint == Hint::Copied;
        let copy = if copied { format!("✓ {}", t("common.copied")) } else { t("profile.share.copyImage") };
        let button = |id, label: String, mark, main| act(id, label, mark, main, self.made.ready().is_some());
        div()
            .flex()
            .flex_col()
            .gap(r(0.5))
            .child(button("copy", copy, if !copied { COPY } else if hand::own() { "" } else { CHECK }, true).when(copied && !hand::own(), |d| d.bg(c("amber"))).on_click(cx.listener(|me, _, _, cx| me.copy(false, cx))))
            .child(button("post", t("profile.share.postX"), X_LOGO, false).on_click(cx.listener(|me, _, _, cx| me.copy(true, cx))))
            .child(button("save", t("profile.share.saveImage"), SAVE, false).on_click(cx.listener(|me, _, _, cx| me.save(cx))))
    }

    /// The line under the buttons: what was done, what went wrong.
    fn hint_line(&self, cx: &mut Context<Self>) -> Div {
        let line = div().flex().flex_wrap().items_center().text_size(u(13.0)).line_height(relative(1.45)).text_color(c("amber"));
        let link = |id: &'static str, label: String| div().id(id).cursor(pointer()).role(Role::Button).aria_label(label.clone()).tab_index(0).font_weight(FontWeight::SEMIBOLD).focus_visible(|s| s.text_color(c("hi"))).map(|d| if hand::own() { d.text_color(c("sky")).hover(|s| s.text_color(hand::on())) } else { d.text_color(c("accent-soft")).underline() }).child(label);
        if matches!(self.made, Load::Failed(_)) {
            let again = link("retry", t("common.retry")).on_click(cx.listener(|me, _, _, cx| me.paint(me.start.clone(), cx)));
            return line.gap(u(4.0)).text_color(c("red-soft")).child(t("profile.share.hint.makeFail")).child(again);
        }
        let key = if cfg!(target_os = "macos") { "⌘V" } else { "Ctrl+V" };
        match &self.hint {
            Hint::None => line,
            Hint::Copied => with_key(line, &tp("profile.share.hint.copy", &[("key", key)])),
            Hint::Posted => with_key(line, &tp("profile.share.hint.x", &[("key", key)])),
            Hint::Saved(path) => {
                let path = std::path::PathBuf::from(path);
                let show = link("reveal", t(if cfg!(target_os = "macos") { "profile.share.hint.finder" } else { "profile.share.hint.folder" })).on_click(move |_, _, cx| cx.reveal_path(&path));
                line.gap_x(u(4.0)).child(t("profile.share.hint.saved")).child(show)
            }
            Hint::SaveFail => line.text_color(c("red-soft")).child(div().w_full().child(t("profile.share.hint.saveFail"))),
        }
    }

    /// Which of your things are on the card, and why one isn't.
    fn note(&self) -> String {
        t(match self.made.ready().map(|m| &m.d) {
            Some(d) if d.anon => "profile.share.note.anon",
            Some(d) if d.rank.is_none() && d.offline => "profile.share.note.offline",
            Some(d) if d.rank.is_none() => "profile.share.note.nobody",
            Some(d) if d.hours.is_none() => "profile.share.note.hidden",
            _ => "profile.share.note.normal",
        })
    }

    fn sheet(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let narrow = window.viewport_size().width < r(46.0).to_pixels(window.rem_size());
        let seg = self.weeks.clone().map(|weeks| {
            glass(div().flex().mt(r(0.875)).p(r(0.1875))).when(hand::own(), |d| d.gap(px(1.0))).id("which").role(Role::RadioGroup).aria_label(t("profile.share.whichWeek")).children(weeks.into_iter().zip(["profile.share.lastWeekBtn", "profile.share.thisWeekBtn"]).enumerate().map(|(i, (week, label))| {
                let on = week == self.start;
                part(("week", i), on)
                    .flex_1()
                    .text_size(u(13.0))
                    .role(Role::RadioButton)
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .child(t(label))
                    .on_click(cx.listener(move |me, _, _, cx| if me.start != week { me.paint(week.clone(), cx) }))
            }))
        });
        let side = div()
            .flex()
            .flex_col()
            .w(r(17.0))
            .when(narrow, |d| d.w_full())
            .child(div().mt(r(0.25)).mr(r(2.5)).text_color(hand::heading(c("hi"))).font_weight(FontWeight::BOLD).text_size(u(hand::either(22.0, 16.0))).line_height(relative(hand::either(1.2, 1.375))).child(t("profile.share.title")))
            .children(seg)
            .child(div().mt(r(0.5)).text_color(c("txt2")).text_size(u(hand::either(14.0, 13.0))).line_height(relative(1.45)).child(t("profile.share.sub")))
            .child(self.acts(cx).mt(r(1.375)))
            .child(self.hint_line(cx).min_h(r(2.5)).mt(r(0.75)))
            .child(div().mt_auto().pt(r(1.0)).map(|d| if hand::own() { d.relative().children(hand::parting()) } else { d.border_t_1().border_color(hand::rim(0.14)) }).text_color(c("txt3")).text_size(u(12.0)).line_height(relative(1.5)).child(common::rich_in(&self.note(), FontWeight::SEMIBOLD, c("txt2"))));
        let edge = |ring: f32| vec![common::inner(1.0, 0.0, ca("accent", ring)), common::inner(0.0, 1.0, Hsla::from(rgb(0xffecd6)).opacity(0.13))];
        let close = if hand::own() { hand::window_close("close").absolute().top(r(0.875)).right(r(0.875)) } else { div()
            .id("close")
            .group("close")
            .absolute()
            .top(r(0.875))
            .right(r(0.875))
            .flex()
            .items_center()
            .justify_center()
            .size(r(2.0))
            .rounded_full()
            .shadow(edge(0.16))
            .bg(ca("glass-top", 0.55))
            .child(icon(ui::icons::CLOSE, 0.96, c("txt2")).group_hover("close", |s| s.text_color(c("hi"))))
            .focus_visible(move |s| s.shadow([edge(0.16), vec![common::around(c("accent-soft"))]].concat())) };
        let close = close
            .cursor(pointer())
            .role(Role::Button)
            .tab_index(0)
            .aria_label(t("common.close"))
            .tooltip(tip(t("profile.share.closeEsc")))
            .on_click(|_, window, cx| layer::close_sheet(window, cx));
        div()
            .id("share-sheet")
            .track_focus(&self.focus)
            .role(Role::Dialog)
            .aria_label(t("profile.share.title"))
            .relative()
            .flex()
            .when(narrow, |d| d.flex_col().items_center().w(r(20.0)))
            .gap(r(if narrow { 1.25 } else { 1.75 }))
            .p(r(if narrow { 1.25 } else { 1.5 }))
            .max_h_full()
            .overflow_y_scroll()
            .rounded(r(1.5))
            .bg(c("panel"))
            .shadow(vec![
                BoxShadow { offset: point(px(0.0), px(24.0)), ..ui::notice::light(black().opacity(0.6), 64.0) },
                common::inner(1.0, 0.0, ca("accent", 0.2)),
                common::inner(0.0, 1.0, Hsla::from(rgb(0xfff4e6)).opacity(0.07)),
            ])
            .as_sheet(ui::line())
            // A light in its upper right corner.
            .when(!hand::own(), |d| d.child(radial((1.0, 0.0), Far::Parts(1.2, 0.6), vec![(0.0, ca("accent", 0.1)), (0.6, ca("accent", 0.0))], 24.0)))
            .font_family(common::sans())
            .text_color(c("txt"))
            .on_key_down(cx.listener(|me, ev: &KeyDownEvent, window, cx| {
                let m = &ev.keystroke.modifiers;
                let copy = match ev.keystroke.key.as_str() {
                    "c" => m.platform || m.control,
                    // On a button Enter presses that button.
                    "enter" => me.focus.is_focused(window),
                    _ => false,
                };
                if copy {
                    me.copy(false, cx);
                    cx.stop_propagation();
                }
            }))
            .child(self.picture(if narrow { 15.0 } else { 22.0 }, cx))
            .child(side)
            .child(close)
            .focus_trap("share-trap", &self.focus)
            .with_animation("rise", Animation::new(Duration::from_millis(260)).with_easing(|k| ui::ease::bezier(0.22, 1.0, 0.36, 1.0, k)), |d, k| d.opacity(k).top(px(8.0 * (1.0 - k))))
    }
}

/// A catalog text with a `<kbd>` in it, the key drawn as a key.
fn with_key(line: Div, html: &str) -> Div {
    let (before, rest) = html.split_once("<kbd>").unwrap_or((html, ""));
    let (key, after) = rest.split_once("</kbd>").unwrap_or(("", rest));
    let words = |s: &str| s.split_whitespace().map(|w| div().mr(u(3.5)).child(w.to_owned())).collect::<Vec<_>>();
    let cap = if hand::own() { ui::kbd(key.to_owned()) } else { div().min_w(u(22.0)).px(u(5.0)).rounded(u(5.0)).border_1().border_color(ca("hi", 0.12)).bg(ca("hi", 0.08)).text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).text_size(u(12.0)).line_height(u(18.0)).text_center().child(key.to_owned()) };
    // What follows the key without a space stays with it.
    let (tail, after) = after.split_at(after.find(' ').unwrap_or(after.len()));
    line.children(words(before)).child(div().flex().items_center().mr(u(3.5)).child(cap).child(tail.to_owned())).children(words(after))
}

/// One of the three: the first in the accent's gradient, the others of glass.
fn act(id: &'static str, label: String, mark: &'static str, main: bool, able: bool) -> Stateful<Div> {
    if hand::own() {
        let key = div().id(id).flex().items_center().justify_center().gap(r(0.5)).h(r(2.75)).px(r(1.125)).border_1().border_color(transparent_black()).whitespace_nowrap().role(Role::Button).aria_label(label.clone()).text_size(u(13.0)).font_weight(FontWeight::BOLD);
        let ink = if !able { c("txt3") } else if main { hand::main_ink() } else { c("txt2") };
        let key = match (able, main) {
            (false, _) => hand::resting(key),
            (_, true) => key.as_main_key().cursor(pointer()).tab_index(0).hover(|s| s.as_main_key_over()),
            _ => key.text_color(c("txt2")).as_key().cursor(pointer()).tab_index(0).hover(|s| s.as_key_over()),
        };
        return key.focus_visible(|s| s.shadow(vec![common::around(hand::on())])).when(!mark.is_empty(), |d| d.child(icon(mark, 12.0 / 12.5, ink))).child(label);
    }
    let ink = c(if main { "ink" } else { "txt" });
    let fill = |a: &str, b: &str| linear_gradient(180.0, linear_color_stop(c(a), 0.0), linear_color_stop(c(b), 1.0));
    let lights = move |hot: bool| {
        if main {
            return vec![common::below(ca("accent", 0.35), 18.0), common::inner(0.0, 1.0, white().opacity(0.4))];
        }
        let (ring, top) = if hot { (0.45, 0.2) } else { (0.2, 0.13) };
        vec![common::inner(1.0, 0.0, ca("accent", ring)), common::inner(0.0, 1.0, Hsla::from(rgb(0xffecd6)).opacity(top))]
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(r(0.5))
        .h(r(2.75))
        .px(r(1.125))
        .rounded_full()
        .group(id)
        .whitespace_nowrap()
        .role(Role::Button)
        .aria_label(label.clone())
        .font_family(common::sans())
        .text_size(u(14.0))
        .text_color(ink)
        .shadow(lights(false))
        .transition(ui::motion::ms(120))
        .map(|d| match main {
            true => d.font_weight(FontWeight::BOLD).bg(fill("accent-soft", "accent")),
            false => d.font_weight(FontWeight::SEMIBOLD).bg(ca("glass-top", 0.55)),
        })
        .map(|d| match (able, main) {
            (false, _) => d.opacity(0.5),
            (_, true) => d.cursor(pointer()).tab_index(0).hover(|s| s.bg(fill("accent-pale", "accent-soft"))),
            _ => d.cursor(pointer()).tab_index(0).hover(move |s| s.shadow(lights(true)).text_color(c("hi"))),
        })
        .when(able, |d| d.focus_visible(move |s| s.shadow([lights(false), vec![common::around(c("accent-soft"))]].concat())))
        .child(icon(mark, 1.12, ink).when(able && !main, |i| i.transition(ui::motion::ms(120)).group_hover(id, |s| s.text_color(c("hi")))))
        .child(label)
}

impl Focusable for ShareCard {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ShareCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.gather(false, cx);
        if self.inbox {
            return self.picture(15.0, cx).into_any_element();
        }
        self.sheet(window, cx).into_any_element()
    }
}

/// Share your week: Last week | This week when last week has your place.
pub fn open(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| ShareCard::new(None, false, cx));
    layer::sheet_deep(view, (0.6, 6.0), window, cx);
}

/// The card of one week (a Monday) with no switch: the board's own week.
pub fn open_week(week: &str, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| ShareCard::new(Some(week.to_owned()), false, cx));
    layer::sheet_deep(view, (0.6, 6.0), window, cx);
}

/// The three buttons of a card that stands in the inbox's page, and what they say.
struct Acts(Entity<ShareCard>);

impl Render for Acts {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.0.update(cx, |card, cx| div().flex().flex_col().w_full().font_family(common::sans()).child(card.acts(cx)).child(card.hint_line(cx).min_h(r(1.25)).mt(r(0.75))))
    }
}

/// The card of the week from Monday `start` ("2026-12-21") for the inbox's page (`inbox::Hooks.week_card`), and beside it its three
/// buttons. Asked for on every draw: both are made once, for as long as they stay in sight.
pub fn week_card(start: &str, window: &mut Window, cx: &mut App) -> [AnyElement; 2] {
    let key = |part: &str| SharedString::from(format!("share-week-{part}-{start}"));
    let card = window.use_keyed_state(key("card"), cx, |_, cx| ShareCard::new(Some(start.to_owned()), true, cx));
    let acts = window.use_keyed_state(key("acts"), cx, |_, cx| {
        cx.observe(&card, |_, _, cx| cx.notify()).detach();
        Acts(card.clone())
    });
    [ui::scope::base(card).into_any_element(), ui::scope::base(acts).into_any_element()]
}

const LIGHT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 352 440" preserveAspectRatio="none"><defs><linearGradient id="l" gradientUnits="userSpaceOnUse" x1="-43.2" y1="161.3" x2="395.2" y2="278.7"><stop offset=".38" stop-opacity="0"/><stop offset=".5" stop-opacity=".16"/><stop offset=".62" stop-opacity="0"/></linearGradient></defs><rect width="352" height="440" fill="url(#l)"/></svg>"##;
pub const SHARE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M8 10.25V1.75M5.25 4.5 8 1.75l2.75 2.75"/><path d="M5.75 6.75H4.5a1.25 1.25 0 0 0-1.25 1.25v5a1.25 1.25 0 0 0 1.25 1.25h7a1.25 1.25 0 0 0 1.25-1.25V8a1.25 1.25 0 0 0-1.25-1.25h-1.25"/></svg>"##;
const COPY: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="5.25" y="5.25" width="8.5" height="8.5" rx="1.5"/><path d="M10.75 5.25V3.75a1.5 1.5 0 0 0-1.5-1.5h-5.5a1.5 1.5 0 0 0-1.5 1.5v5.5a1.5 1.5 0 0 0 1.5 1.5h1.5"/></svg>"##;
const CHECK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m3.25 8.5 3 3 6.5-7"/></svg>"##;
const SAVE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M8 2v8.25M4.75 7 8 10.25 11.25 7"/><path d="M2.75 11v1.75a1.25 1.25 0 0 0 1.25 1.25h8a1.25 1.25 0 0 0 1.25-1.25V11"/></svg>"##;
const X_LOGO: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="#000" d="M12.2 1.5h2.2L9.6 7l5.6 7.5h-4.4L7.4 10l-3.9 4.5H1.3l5.2-5.9L1.1 1.5h4.5l3.1 4.1zm-.8 11.7h1.2L5 2.7H3.7z"/></svg>"##;

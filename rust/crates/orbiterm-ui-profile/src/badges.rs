//! Badges on a profile (badges.js): the badge a person displays (`Showcase`, in the profile's hero) and the inventory under
//! it (`Inventory`), as CS:GO's collectibles: dark tiles with the badge's own colour along the bottom, a card on hover, a
//! menu on a click to display one of yours beside your name, and the Service Medal banner at level 60.
//! `mini` is a small badge beside a name with its card on hover.

use crate::badge_art as art;
use crate::common::{self, b as jb, int, list, n as jn, opt, s as js};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{i18n, t, tp};
use orbiterm_ui::{c, ca, em, menu, online};
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

const MUTED: u32 = 0x8b929b;
const BODY: u32 = 0xe6e8eb;

/// A CSS px as the em of the app's 12.5 pt text.
fn p(px: f32) -> Rems {
    em(px / 12.5)
}

// ---------- the shared store ----------

type Pick = Rc<dyn Fn(Option<String>, &mut Window, &mut App)>;

/// What every badge view of a window reads: yours (`GET v1/badges`) and the others' that were asked for.
pub struct Store {
    mine: Option<Value>,
    mine_asked: bool,
    others: HashMap<String, (Instant, Value)>,
    asked: HashMap<String, Instant>,
    /// The badge picked while the profile is being edited and not saved yet (`Some(None)`: none picked).
    preview: Option<Option<String>>,
    picker: Option<Pick>,
    /// A badge just put on display drops into its slot.
    landing: Option<(String, Instant)>,
    _live: Option<Subscription>,
}

/// How long the landing lasts; its hit (`LAND_HIT`) is the hit of its sound.
const LAND: f32 = 1.2;
const LAND_HIT: f32 = 0.36;

struct Handle(Entity<Store>);
impl Global for Handle {}

pub fn store(cx: &mut App) -> Entity<Store> {
    if let Some(h) = cx.try_global::<Handle>() {
        return h.0.clone();
    }
    let e = cx.new(|cx| Store {
        mine: None,
        mine_asked: false,
        others: HashMap::new(),
        asked: HashMap::new(),
        preview: None,
        picker: None,
        landing: None,
        _live: common::on_live(cx, |s: &mut Store, kind, ev, cx| {
            if matches!(kind, "badge" | "badge_featured" | "hello") || kind == "account" && js(ev, "event") != "devices" {
                s.load_mine(cx);
            }
        }),
    });
    cx.set_global(Handle(e.clone()));
    art::refresh(cx);
    e
}

impl Store {
    fn shown(&self) -> Option<String> {
        match &self.preview {
            Some(p) => p.clone(),
            None => self.mine.as_ref().and_then(|m| opt(m, "featured")),
        }
    }

    pub fn mine(&self) -> Option<&Value> {
        self.mine.as_ref()
    }

    /// The badge beside your name: its id and tier.
    pub fn displayed(&self) -> Option<(String, i64)> {
        let m = self.mine.as_ref()?;
        let id = opt(m, "featured")?;
        let tier = list(m, "badges").iter().find(|b| js(b, "id") == id).map(|b| int(b, "tier"))?;
        (tier > 0).then_some((id, tier))
    }

    /// When `id` was put on display, while it lands.
    pub fn landing(&self, id: &str) -> Option<Instant> {
        self.landing.as_ref().filter(|(l, at)| l == id && at.elapsed().as_secs_f32() < LAND + 0.1).map(|(_, at)| *at)
    }

    /// Asks for yours once.
    pub fn want_mine(&mut self, cx: &mut Context<Self>) {
        if !self.mine_asked {
            self.load_mine(cx);
        }
    }

    /// Asks for yours again.
    pub fn load_mine(&mut self, cx: &mut Context<Self>) {
        self.mine_asked = true;
        let task = online::ask(cx, orbiterm_cloud::badges::mine);
        cx.spawn(async move |this, cx| {
            let answer = task.await;
            let _ = this.update(cx, |s, cx| match answer {
                Ok(v) => {
                    s.mine = Some(v);
                    cx.notify();
                }
                Err(_) => s.mine_asked = s.mine.is_some(),
            });
        })
        .detach();
    }

    /// Somebody else's, kept for a minute.
    pub fn load_of(&mut self, owner: &str, cx: &mut Context<Self>) {
        if self.others.get(owner).is_some_and(|(at, _)| at.elapsed() < Duration::from_secs(60)) || self.asked.get(owner).is_some_and(|at| at.elapsed() < Duration::from_secs(10)) {
            return;
        }
        self.asked.insert(owner.to_owned(), Instant::now());
        let id = owner.to_owned();
        let task = {
            let id = id.clone();
            online::ask(cx, move |c| orbiterm_cloud::badges::of(c, &id))
        };
        cx.spawn(async move |this, cx| {
            let v = match task.await {
                Ok(v) => v,
                Err(e) => json!({ "error": e.message() }),
            };
            let _ = this.update(cx, |s, cx| {
                s.others.insert(id, (Instant::now(), v));
                cx.notify();
            });
        })
        .detach();
    }

    /// Badges already fetched (the profile screen's answer).
    pub fn ingest(&mut self, owner: &str, data: Value, cx: &mut Context<Self>) {
        if owner == "me" {
            self.mine = Some(data);
        } else {
            self.others.insert(owner.to_owned(), (Instant::now(), data));
        }
        cx.notify();
    }

    /// The badge picked in the profile editor and not saved yet (`None`: none picked, the saved one shows); `picker` takes a
    /// pick made on the page (menu), else the page displays it at once.
    pub fn set_preview(&mut self, preview: Option<Option<String>>, picker: Option<Pick>, cx: &mut Context<Self>) {
        self.preview = preview;
        self.picker = picker;
        cx.notify();
    }

    /// Displays one of yours beside your name (`None`: none).
    pub fn feature(&mut self, id: Option<String>, quiet: bool, cx: &mut Context<Self>) {
        let name = id.as_deref().and_then(|i| self.mine.as_ref().map(|m| (i, m))).and_then(|(i, m)| list(m, "badges").iter().find(|b| js(b, "id") == i).map(|b| art::name(&js(b, "id"), &js(b, "name"), cx)));
        let want = id.clone();
        let task = online::ask(cx, move |c| orbiterm_cloud::badges::feature(c, want.as_deref()));
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |s, cx| match r {
                Ok(v) => {
                    let featured = opt(&v, "featured");
                    if let Some(m) = s.mine.as_mut() {
                        m["featured"] = featured.clone().map_or(Value::Null, Value::String);
                    }
                    if let Some(id) = &featured {
                        s.landing = Some((id.clone(), Instant::now()));
                        // Quieter than the moments' own, as the reveal of a badge.
                        orbiterm_ui::sound::sample("badge-equip", 0.65, 0.0);
                    }
                    if !quiet {
                        orbiterm_ui::layer::toast(if featured.is_some() { tp("badges.toast.shown", &[("name", &name.unwrap_or_else(|| t("badges.toast.yourBadge")))]) } else { t("badges.toast.hidden") }, cx);
                    }
                    cx.notify();
                }
                Err(e) => {
                    if !quiet {
                        orbiterm_ui::layer::toast_error(if e.message() == "not_yours" { t("badges.toast.notEarned") } else { t("badges.toast.failed") }, cx);
                    }
                }
            });
        })
        .detach();
    }
}

// ---------- reading a badge ----------

/// A badge as the lists show it, the general facts of `mine` filled in.
#[derive(Clone)]
struct Badge {
    id: String,
    tier: i64,
    name: String,
    how: String,
    rare: Option<f64>,
    tiered: bool,
    top: bool,
    earned_at: Option<String>,
    progress: Option<Value>,
}

fn read(b: &Value, general: Option<&Value>, cx: &mut App) -> Badge {
    let id = js(b, "id");
    let g = |k: &str| b.get(k).filter(|v| !v.is_null()).or_else(|| general.and_then(|g| g.get(k))).cloned();
    let tier = int(b, "tier");
    let tiers = g("tiers").and_then(|v| v.as_i64()).unwrap_or(1);
    let tiered = g("tiered").and_then(|v| v.as_bool()).unwrap_or_else(|| tiers > 1 || art::is_tiered(&id, None));
    Badge {
        name: art::name(&id, &js(b, "name"), cx),
        how: g("how").and_then(|v| v.as_str().map(|how| art::how(&id, how))).unwrap_or_default(),
        rare: g("rare").or_else(|| g("rarity")).and_then(|v| v.as_f64()),
        top: g("top").and_then(|v| v.as_bool()).unwrap_or(tier >= tiers),
        tiered,
        earned_at: opt(b, "earnedAt"),
        progress: b.get("progress").filter(|v| v.is_object()).cloned(),
        tier,
        id,
    }
}

fn tier_line(b: &Badge, cx: &mut App) -> String {
    let line = art::tier_name(&b.id, b.tier, Some(b.tiered), cx);
    if line.is_empty() { t("badges.earned") } else { line }
}

fn number(v: f64) -> String {
    if v.fract() == 0.0 {
        return i18n::grouped(v as i64);
    }
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if i18n::lang() == "tr" { s.replace('.', ",") } else { s.to_owned() }
}

pub(crate) fn amount(pr: &Value) -> String {
    let (value, next) = (jn(pr, "value"), jn(pr, "next"));
    let unit = js(pr, "unit");
    let hours = unit == "h";
    let (v, nx) = if hours { ((value / 3600.0).floor(), next / 3600.0) } else { (value, next) };
    if unit == "days" && next >= 86400.0 {
        return tp("badges.amount.days", &[("value", &((value / 86400.0).floor() as i64).to_string()), ("next", &((next / 86400.0).round() as i64).to_string())]);
    }
    let words = if unit.is_empty() { String::new() } else { format!(" {}", common::text_if(&format!("badges.unit.{unit}")).unwrap_or(unit)) };
    format!("{} / {}{words}", v.min(nx) as i64, nx as i64)
}

// ---------- the card on hover ----------

#[derive(Clone)]
struct Card {
    q: Hsla,
    /// The big badge (hover card of a small one) or the plain card of the inventory.
    big: Option<(String, i64)>,
    name: String,
    tier: String,
    how: String,
    progress: Option<(String, f32, String)>,
    top: bool,
    rare: Option<(String, bool)>,
    earned: Option<String>,
    hint: Option<String>,
}

/// The card, written again when more is known of the badge.
struct Hover {
    make: Box<dyn Fn(&mut App) -> Card>,
    card: Card,
    _sub: Subscription,
}

/// A tooltip that shows the card `make` writes.
fn hover(make: impl Fn(&mut App) -> Card + Clone + 'static) -> impl Fn(&mut Window, &mut App) -> AnyView {
    move |_, cx| {
        let (make, store) = (make.clone(), store(cx));
        let card = make(cx);
        cx.new(|cx| {
            let sub = cx.observe(&store, |h: &mut Hover, _, cx| {
                h.card = (h.make)(cx);
                cx.notify();
            });
            Hover { make: Box::new(make), card, _sub: sub }
        })
        .into()
    }
}

impl Render for Hover {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.card.draw(cx)
    }
}

impl Card {
    fn draw(&self, cx: &mut App) -> Div {
        let grey = |s: String| div().text_color(rgb(MUTED)).text_size(p(12.0)).child(s);
        let head = match &self.big {
            Some((id, tier)) => div()
                .flex()
                .items_center()
                .gap(p(12.0))
                .child(art::view(id, *tier, 96.0 / 12.5, cx))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(p(4.0))
                        .min_w_0()
                        .child(div().text_color(art::bright(self.q)).font_weight(FontWeight::BOLD).text_size(p(18.0)).child(self.name.clone()))
                        .child(grey(self.tier.clone())),
                )
                .into_any_element(),
            None => div()
                .flex()
                .flex_col()
                .gap(p(2.0))
                .child(div().text_color(art::bright(self.q)).font_weight(FontWeight::BOLD).text_size(p(16.0)).child(self.name.clone()))
                .child(grey(self.tier.clone()))
                .into_any_element(),
        };
        div()
            .flex()
            .flex_col()
            .gap(p(5.0))
            .w(p(if self.big.is_some() { 300.0 } else { 280.0 }))
            .px(p(12.0))
            .pt(p(10.0))
            .pb(p(12.0))
            .border_1()
            .border_t_3()
            .border_color(self.q.opacity(0.55))
            .rounded(p(4.0))
            .bg(rgba(0x111317f7))
            .shadow_lg()
            .text_color(rgb(0xc9ced4))
            .font_family(orbiterm_ui::mono())
            .text_size(p(12.0))
            .child(head)
            .when(!self.how.is_empty(), |d| d.child(div().text_color(rgb(BODY)).line_height(relative(1.45)).child(self.how.clone())))
            .when_some(self.progress.clone(), |d, (label, share, text)| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(p(8.0))
                        .text_size(p(11.0))
                        .child(div().text_color(rgb(MUTED)).child(label))
                        .child(div().flex_1().h(px(4.0)).rounded(px(2.0)).bg(rgb(0x33373d)).child(div().h_full().w(relative(share)).rounded(px(2.0)).bg(self.q)))
                        .child(div().text_color(rgb(BODY)).child(text)),
                )
            })
            .when(self.top, |d| d.child(div().text_color(rgb(BODY)).font_weight(FontWeight::SEMIBOLD).text_size(p(12.0)).child(t("badges.topTier"))))
            .when_some(self.rare.clone(), |d, (text, hot)| d.child(div().text_size(p(12.0)).text_color(if hot { rgb(0xffd23f) } else { rgb(MUTED) }).when(hot, |d| d.font_weight(FontWeight::BOLD)).child(text)))
            .when_some(self.earned.clone(), |d, e| d.child(grey(e)))
            .when_some(self.hint.clone(), |d, h| d.child(div().mt(p(3.0)).text_color(rgb(0x6b7179)).text_size(p(11.0)).child(h)))
    }
}

fn rare_line(b: &Badge) -> Option<(String, bool)> {
    let r = b.rare?;
    let hot = r <= 5.0;
    let text = tp(if b.tiered { "badges.rarity.tier" } else { "badges.rarity.badge" }, &[("pct", &number(r))]);
    Some((if hot { format!("{}{text}", t("badges.rarePrefix")) } else { text }, hot))
}

fn card_for(b: &Badge, mine: bool, own_hint: Option<String>, big: bool, cx: &mut App) -> Card {
    let progress = b
        .progress
        .as_ref()
        .filter(|pr| mine && !b.top && b.tier == 0 && (b.tiered || jn(pr, "next") != 1.0))
        .map(|pr| {
            let next = if b.tiered { art::tier_name(&b.id, 1, Some(true), cx) } else { String::new() };
            let label = if next.is_empty() { t("badges.progress") } else { tp("badges.toTier", &[("tier", &next)]) };
            let share = if jn(pr, "next") > 0.0 { (jn(pr, "value") / jn(pr, "next")).clamp(0.0, 1.0) as f32 } else { 0.0 };
            (label, share, amount(pr))
        });
    Card {
        q: if b.tier > 0 { art::glow(&b.id, b.tier) } else { art::grey() },
        big: big.then(|| (b.id.clone(), b.tier)),
        name: b.name.clone(),
        tier: tier_line(b, cx),
        how: b.how.clone(),
        progress,
        top: mine && b.tiered && b.top && !b.id.starts_with("service-"),
        rare: rare_line(b),
        earned: b.earned_at.as_deref().map(|d| tp("badges.earnedOn", &[("date", &common::long_date(d, true))])),
        hint: own_hint,
    }
}

// ---------- a small badge beside a name ----------

/// A displayed badge beside a name (`size` em wide), its card on hover. `owner`: whose it is (an account id), none for yours.
pub fn mini(id: &str, tier: i64, size: f32, owner: Option<&str>, cx: &mut App) -> Stateful<Div> {
    let (bid, owner) = (id.to_owned(), owner.map(str::to_owned));
    let line = art::tier_name(id, tier, None, cx);
    let label = format!("{}{}", art::name(id, "", cx), if line.is_empty() { String::new() } else { format!(" · {line}") });
    let ask = owner.clone();
    let card = move |cx: &mut App| {
        let all = store(cx);
        let all = all.read(cx);
        let of = |v: Option<&Value>| v.and_then(|d| list(d, "badges").iter().find(|x| js(x, "id") == bid)).cloned();
        let general = of(all.mine());
        let found = match &owner {
            Some(o) => of(all.others.get(o).map(|(_, v)| v)),
            None => general.clone(),
        };
        let mut badge = read(found.as_ref().or(general.as_ref()).unwrap_or(&json!({ "id": bid })), general.as_ref(), cx);
        badge.tier = tier;
        if found.is_none() {
            badge.earned_at = None;
        }
        badge.top &= owner.is_none() && found.is_some();
        card_for(&badge, owner.is_none(), None, true, cx)
    };
    let tip = hover(card);
    div().id(SharedString::from(format!("mini-{id}-{tier}"))).flex().flex_none().items_center().aria_label(label).child(art::view(id, tier, size, cx)).tooltip(move |window, cx| {
        if let Some(o) = &ask {
            store(cx).update(cx, |s, cx| s.load_of(o, cx));
        }
        tip(window, cx)
    })
}

// ---------- the badge displayed (the profile's hero) ----------

pub struct Showcase {
    owner: String,
    is_self: bool,
    store: Entity<Store>,
    menu: OpenMenu,
    _sub: Subscription,
}

impl Showcase {
    pub fn new(owner: &str, is_self: bool, cx: &mut Context<Self>) -> Self {
        let is_self = is_self || owner == "me";
        let store = store(cx);
        let sub = cx.observe(&store, |_, _, cx| cx.notify());
        let owner = owner.to_owned();
        store.update(cx, |s, cx| {
            if is_self {
                s.load_mine(cx);
            } else {
                s.load_of(&owner, cx);
            }
        });
        Showcase { owner, is_self, store, menu: None, _sub: sub }
    }

    /// The profile screen's answer for `badges`.
    pub fn ingest(&mut self, data: Value, cx: &mut Context<Self>) {
        let owner = if self.is_self { "me".to_owned() } else { self.owner.clone() };
        self.store.update(cx, |s, cx| s.ingest(&owner, data, cx));
    }
}

/// `v` between the points (time, value) of an animation, in a straight line.
fn along(points: &[(f32, f32)], at: f32) -> f32 {
    let i = points.iter().position(|(t, _)| *t > at).unwrap_or(points.len());
    match (i.checked_sub(1).map(|i| points[i]), points.get(i)) {
        (Some((t0, a)), Some((t1, b))) => a + (b - a) * (at - t0) / (t1 - t0),
        (Some((_, a)), None) => a,
        (None, Some((_, b))) => *b,
        (None, None) => 0.0,
    }
}

/// The displayed badge's box (`side` px): still, or `at` seconds into its landing: it drops in from above, hits the slot and
/// settles, a ring running out from it.
fn dropping(picture: Arc<RenderImage>, side: f32, q: Hsla, at: f32) -> Div {
    let k = (at / LAND).clamp(0.0, 1.0);
    let scale = along(&[(0.0, 1.9), (0.3, 0.9), (0.42, 1.07), (0.58, 0.98), (1.0, 1.0)], k);
    let size = side * scale;
    let ring = ((at - LAND_HIT) / 0.75).clamp(0.0, 1.0);
    let out = 1.0 - (1.0 - ring).powi(3);
    let wide = side * 1.43 * (0.4 + 2.0 * out);
    div()
        .relative()
        .flex_none()
        .size(p(side))
        .when(ring > 0.0 && ring < 1.0, |d| d.child(div().absolute().left(p((side - wide) / 2.0)).top(p((side - wide) / 2.0)).size(p(wide)).rounded_full().border_2().border_color(blend(white(), q, 0.3).opacity(0.9 * (1.0 - out)))))
        .child(
            div()
                .absolute()
                .left(p((side - size) / 2.0))
                .top(p((side - size) / 2.0 + along(&[(0.0, -46.0), (0.3, 0.0)], k)))
                .size(p(size))
                .opacity(along(&[(0.0, 0.0), (0.3, 1.0)], k))
                .child(img(picture).size_full()),
        )
}

/// `a` with `share` of `b` in it.
fn blend(a: Hsla, b: Hsla, share: f32) -> Hsla {
    let (a, b) = (Rgba::from(a), Rgba::from(b));
    let mix = |a: f32, b: f32| a + (b - a) * share;
    Rgba { r: mix(a.r, b.r), g: mix(a.g, b.g), b: mix(a.b, b.b), a: mix(a.a, b.a) }.into()
}

/// A band of light that crosses a box once, `k` 0..1 of its way.
fn gleam(k: f32) -> Div {
    let light = |at: f32| linear_color_stop(white().opacity(at), if at > 0.0 { 1.0 } else { 0.0 });
    let half = |angle: f32| div().h_full().flex_1().bg(linear_gradient(angle, light(0.0), light(0.4)));
    div().absolute().top_0().bottom_0().left(relative(-0.4 + 1.8 * k)).w(relative(0.3)).flex().child(half(90.0)).child(half(270.0))
}

impl Showcase {
    fn filled(&self, b: Badge, cx: &mut Context<Self>) -> AnyElement {
        let q = art::glow(&b.id, b.tier);
        let line = tier_line(&b, cx);
        let (is_self, at) = (self.is_self, self.store.read(cx).landing(&b.id));
        let words = div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap(p(2.0))
            .child(div().text_color(rgb(MUTED)).text_size(p(10.0)).font_weight(FontWeight::BOLD).child(t("badges.displayed")))
            .child(orbiterm_ui::one_line(b.name.clone()).text_color(white()).font_family(common::sans()).font_weight(FontWeight::SEMIBOLD).text_size(p(15.0)))
            .child(div().text_color(art::bright(q)).font_family(common::sans()).text_size(p(13.0)).child(line.clone()));
        let row = |art: AnyElement| div().flex().items_center().gap(p(16.0)).px(p(16.0)).py(p(14.0)).child(art).child(words);
        let slot = div().relative().overflow_hidden().rounded(p(4.0)).border_1().bg(linear_gradient(100.0, linear_color_stop(q.opacity(0.3), 0.0), linear_color_stop(rgb(0x0c0d10).opacity(0.92), 0.85)));
        let picture = at.and_then(|at| Some((at, art::art(&b.id, b.tier, 112, false, cx).0?)));
        let slot = match picture {
            Some((at, picture)) if !cx.reduce_motion() => {
                let hit = LAND_HIT;
                slot.child(row(div().size(p(56.0)).flex_none().into_any_element()))
                    .with_animation(ElementId::Name(format!("land-{at:?}").into()), Animation::new(Duration::from_secs_f32(LAND)), move |d, k| {
                        let now = k * LAND;
                        // The slot flashes with the hit.
                        let flash = if now < hit { 0.0 } else { 1.0 - (now - hit) / (LAND - hit) };
                        d.border_color(blend(q.opacity(0.7), white(), flash))
                            .child(div().absolute().inset_0().bg(q.opacity(0.5 * flash)))
                            .child(div().absolute().left(p(16.0)).top(p(14.0)).child(dropping(picture.clone(), 56.0, q, now)))
                            .when(now > 0.5, |d| d.child(gleam((now - 0.5) / (LAND - 0.5))))
                    })
                    .into_any_element()
            }
            _ => slot.border_color(q.opacity(0.7)).child(row(art::view(&b.id, b.tier, 56.0 / 12.5, cx).into_any_element())).into_any_element(),
        };
        let (b2, aria) = (b.clone(), format!("{}: {}, {line}", t("badges.displayed"), b.name));
        div()
            .id("show-slot")
            .aria_label(aria)
            .child(slot)
            .tooltip(hover(move |cx| card_for(&b, is_self, None, true, cx)))
            .when(is_self, |d| {
                d.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                        let item = display_item(&b2, cx);
                        open_menu(|s: &mut Showcase| &mut s.menu, this, item, ev.position, window, cx);
                    }),
                )
            })
            .into_any_element()
    }
}

impl Render for Showcase {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let all = self.store.read(cx);
        let data = if self.is_self { all.mine() } else { all.others.get(&self.owner).map(|(_, v)| v) };
        let shown = if self.is_self { all.shown() } else { data.and_then(|d| opt(d, "featured")) };
        let of = |v: Option<&Value>, id: &str| v.and_then(|d| list(d, "badges").iter().find(|x| js(x, "id") == id)).cloned();
        let raw = shown.and_then(|id| of(data, &id).filter(|b| int(b, "tier") > 0).map(|b| (b, of(all.mine(), &id))));
        let signed_out = data.is_some_and(|d| d.get("signedIn").and_then(Value::as_bool) == Some(false));
        let slot = match raw {
            Some((raw, general)) => {
                let b = read(&raw, general.as_ref(), cx);
                self.filled(b, cx)
            }
            None if !self.is_self => div().into_any_element(),
            None => div()
                .flex()
                .items_center()
                .gap(p(16.0))
                .px(p(16.0))
                .py(p(14.0))
                .rounded(p(4.0))
                .border_1()
                .border_dashed()
                .border_color(white().opacity(0.18))
                .bg(black().opacity(0.3))
                .text_color(rgb(MUTED))
                .child(div().size(p(56.0)).flex_none().flex().items_center().justify_center().text_size(p(28.0)).text_color(white().opacity(0.14)).child("◆"))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(p(2.0))
                        .child(div().text_size(p(10.0)).font_weight(FontWeight::BOLD).child(t("badges.displayed")))
                        .child(div().text_size(p(13.0)).font_family(common::sans()).child(t(if signed_out { "badges.slot.signIn" } else { "badges.slot.empty" }))),
                )
                .into_any_element(),
        };
        div().child(slot).children(self.menu.as_ref().map(|(m, _)| m.clone()))
    }
}

// ---------- the menu ----------

type OpenMenu = Option<(Entity<menu::Menu>, Subscription)>;

/// What a click on one of yours offers: to display it, or to stop. The profile editor takes the pick while it is open.
fn display_item(b: &Badge, cx: &mut App) -> menu::Item {
    let store = store(cx);
    let all = store.read(cx);
    if b.tier == 0 {
        return menu::Item::Off(tp("badges.menu.locked", &[("how", &b.how)]).into());
    }
    let off = all.shown().as_deref() == Some(&b.id);
    let pick = (!off).then(|| b.id.clone());
    let picker = all.picker.clone();
    menu::Item::new(t(if off { "badges.menu.off" } else { "badges.menu.on" }), move |window, cx| match &picker {
        Some(f) => f(pick.clone(), window, cx),
        None => store.update(cx, |s, cx| s.feature(pick.clone(), false, cx)),
    })
}

/// Opens a menu of one line kept in `slot` of the view.
fn open_menu<V: 'static>(slot: fn(&mut V) -> &mut OpenMenu, view: &mut V, item: menu::Item, at: Point<Pixels>, window: &mut Window, cx: &mut Context<V>) {
    let m = menu::Menu::open(vec![item], at, window, cx);
    let sub = cx.subscribe(&m, move |this, _, _: &DismissEvent, cx| {
        *slot(this) = None;
        cx.notify();
    });
    *slot(view) = Some((m, sub));
    cx.notify();
}

// ---------- the Service Medal ----------

const GOLD: u32 = 0xffc440;

/// At level 60: this year's Service Medal waits, in gold with light running round its edge, and a button that asks once more
/// before the level goes back to 1.
struct Medal {
    store: Entity<Store>,
    asking: bool,
    busy: bool,
    _sub: Subscription,
}

impl Medal {
    fn new(store: Entity<Store>, cx: &mut Context<Self>) -> Self {
        let sub = cx.observe(&store, |_, _, cx| cx.notify());
        Medal { store, asking: false, busy: false, _sub: sub }
    }

    /// The badge of this year and the levels of it held; none while no medal waits.
    fn waits(&self, cx: &App) -> Option<(i32, i64)> {
        use chrono::Datelike;
        let mine = self.store.read(cx).mine()?;
        mine.get("prestige").filter(|p| jb(p, "can"))?;
        let year = chrono::Local::now().year();
        let have = list(mine, "badges").iter().find(|b| js(b, "id") == format!("service-{year}")).map_or(0, |b| int(b, "tier"));
        (have < 6).then_some((year, have))
    }

    fn take(&mut self, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();
        let task = online::ask(cx, orbiterm_cloud::badges::prestige);
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| {
                m.busy = false;
                match r {
                    Ok(v) => {
                        m.asking = false;
                        let year = js(&v, "badge");
                        orbiterm_ui::layer::toast(tp("badges.toast.medalDone", &[("year", year.get(8..).unwrap_or("")), ("level", &int(&v, "tier").to_string())]), cx);
                        if let Some(o) = online::Online::global(cx) {
                            o.read(cx).cloud.kick();
                        }
                        m.store.update(cx, |s, cx| s.load_mine(cx));
                    }
                    Err(e) => orbiterm_ui::layer::toast_error(t(if e.message() == "not_yet" { "badges.toast.notYet" } else { "badges.toast.failedDo" }), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn ask(&mut self, on: bool, cx: &mut Context<Self>) {
        self.asking = on;
        cx.notify();
    }
}

/// The gold button, a light crossing it now and then.
fn gold(id: &'static str, label: String, now: f32) -> Stateful<Div> {
    let k = (now / 2.6).fract();
    div()
        .id(id)
        .relative()
        .overflow_hidden()
        .flex_none()
        .px(p(22.0))
        .py(p(13.0))
        .rounded(p(6.0))
        .border_1()
        .border_color(rgb(0xfff0c8).opacity(0.6))
        .bg(linear_gradient(180.0, linear_color_stop(rgb(0xffe08a), 0.0), linear_color_stop(rgb(0xf09a18), 1.0)))
        .text_color(rgb(0x2a1a00))
        .font_weight(FontWeight::BLACK)
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|s| s.border_color(white()))
        .aria_label(label.clone())
        .child(label)
        .when(k > 0.55, |d| d.child(gleam((k - 0.55) / 0.45)))
}

/// A light that runs round the edge of the box it stands in.
fn running_edge(now: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            let (w, h) = (b.size.width.as_f32(), b.size.height.as_f32());
            let round = 2.0 * (w + h);
            let (step, head) = (6.0, (now / 3.5).fract() * round);
            for i in 0..36 {
                let at = (head - i as f32 * step).rem_euclid(round);
                let (x, y, wide) = if at < w {
                    (at, 0.0, true)
                } else if at < w + h {
                    (w - 2.0, at - w, false)
                } else if at < 2.0 * w + h {
                    (2.0 * w + h - at, h - 2.0, true)
                } else {
                    (0.0, round - at, false)
                };
                let side = if wide { size(px(step), px(2.0)) } else { size(px(2.0), px(step)) };
                let light = 1.0 - i as f32 / 36.0;
                window.paint_quad(fill(Bounds { origin: b.origin + point(px(x), px(y)), size: side }, rgb(0xfff3d0).opacity(light * light)));
            }
        },
    )
    .absolute()
    .inset_0()
}

impl Render for Medal {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some((year, have)) = self.waits(cx) else { return div().into_any_element() };
        let (id, next) = (format!("service-{year}"), have + 1);
        let q = art::glow(&id, next);
        let now = if cx.reduce_motion() { 0.0 } else { common::clock() };
        let pips = (0..6).map(|i| {
            let color = art::glow(&id, i + 1);
            let fill = if i < have { 1.0 } else if i == have { 0.41 - 0.29 * (now * std::f32::consts::TAU / 1.2).cos() } else { 0.12 };
            let side = 11.0;
            canvas(
                |_, _, _| (),
                move |b, _, window, _| {
                    let (mid, r) = (b.center(), b.size.width / 2.0);
                    let corners = |r: Pixels| [point(mid.x, mid.y - r), point(mid.x + r, mid.y), point(mid.x, mid.y + r), point(mid.x - r, mid.y)];
                    let mut diamond = |mut path: PathBuilder, r: Pixels, color: Hsla| {
                        path.add_polygon(&corners(r), true);
                        if let Ok(path) = path.build() {
                            window.paint_path(path, color);
                        }
                    };
                    diamond(PathBuilder::fill(), r, color.opacity(fill));
                    diamond(PathBuilder::stroke(px(1.5)), r - px(0.75), color.opacity(0.9));
                },
            )
            .size(p(side * 1.41))
        });
        let action = if self.asking {
            div()
                .flex()
                .flex_wrap()
                .justify_end()
                .items_center()
                .gap(p(10.0))
                .child(div().text_color(rgb(0xffd76a)).font_weight(FontWeight::BOLD).child(t("badges.medal.ask")))
                .child(gold("sm-yes", t("badges.medal.yes"), now).when(self.busy, |d| d.opacity(0.5)).when(!self.busy, |d| d.on_click(cx.listener(|m, _, _, cx| m.take(cx)))))
                .child(
                    div()
                        .id("sm-no")
                        .px(p(14.0))
                        .py(p(12.0))
                        .rounded(p(6.0))
                        .border_1()
                        .border_color(white().opacity(0.25))
                        .text_color(rgb(0xc9ced4))
                        .cursor_pointer()
                        .hover(|s| s.border_color(white().opacity(0.5)))
                        .aria_label(t("badges.medal.cancel"))
                        .child(t("badges.medal.cancel"))
                        .on_click(cx.listener(|m, _, _, cx| m.ask(false, cx))),
                )
        } else {
            div().child(gold("sm-get", t("badges.medal.get"), now).on_click(cx.listener(|m, _, _, cx| m.ask(true, cx))))
        };
        let lift = -3.0 + 3.0 * (now * std::f32::consts::TAU / 3.8).cos();
        div()
            .relative()
            .flex()
            .items_center()
            .gap(p(24.0))
            .px(p(24.0))
            .py(p(18.0))
            .mb(p(18.0))
            .rounded(p(8.0))
            .overflow_hidden()
            .border_2()
            .border_color(rgb(GOLD).opacity(0.35))
            .bg(linear_gradient(100.0, linear_color_stop(rgb(0x2e2510), 0.0), linear_color_stop(rgb(0x15161b), 0.6)))
            .font_family(orbiterm_ui::mono())
            .child(div().absolute().top_0().bottom_0().left_0().w(p(240.0)).bg(linear_gradient(90.0, linear_color_stop(q.opacity(0.32), 0.0), linear_color_stop(q.opacity(0.0), 1.0))))
            .child(running_edge(now))
            .child(common::tick(50))
            .child(div().relative().flex_none().size(p(132.0)).child(div().absolute().left_0().top(p(lift)).child(art::art_view(&id, next, 132.0 / 12.5, true, cx))))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(p(6.0))
                    .child(div().text_color(rgb(0xffd76a)).text_size(p(9.75)).font_weight(FontWeight::EXTRA_BOLD).child(t("badges.medal.level60")))
                    .child(div().text_color(rgb(GOLD)).text_size(p(25.0)).line_height(relative(1.05)).font_weight(FontWeight::BLACK).child(tp("badges.medal.title", &[("year", &year.to_string())])))
                    .child(div().text_color(rgb(0xd4d7dc)).child(if have > 0 { tp("badges.medal.textNext", &[("level", &next.to_string())]) } else { t("badges.medal.textFirst") }))
                    .child(div().flex().items_center().gap(p(4.0)).children(pips).child(div().ml(p(8.0)).text_color(rgb(MUTED)).text_size(p(10.6)).child(tp("badges.medal.pips", &[("have", &have.to_string())])))),
            )
            .child(div().relative().flex_shrink(1.0).child(action))
            .into_any_element()
    }
}

// ---------- the inventory ----------

/// What the inventory asks of the window around it.
pub enum InventoryEvent {
    /// "sign in" on a guest's page.
    SignIn,
}

/// Something the page puts into the inventory's box.
type Part = Rc<dyn Fn(f32, &mut Window, &mut App) -> Option<AnyElement>>;

pub struct Inventory {
    owner: String,
    is_self: bool,
    store: Entity<Store>,
    menu: OpenMenu,
    medal: Entity<Medal>,
    width: Rc<Cell<f32>>,
    /// Stands at the end of the heading's line (who sees the badges).
    pub head: Option<Part>,
    /// Whether the content is dimmed: only you see it.
    pub dim: bool,
    _sub: Subscription,
}

impl EventEmitter<InventoryEvent> for Inventory {}

impl Inventory {
    pub fn new(owner: &str, is_self: bool, cx: &mut Context<Self>) -> Self {
        let is_self = is_self || owner == "me";
        let store = store(cx);
        let sub = cx.observe(&store, |_, _, cx| cx.notify());
        let owner = owner.to_owned();
        store.update(cx, |s, cx| if is_self { s.want_mine(cx) } else { s.load_of(&owner, cx) });
        let medal = cx.new(|cx| Medal::new(store.clone(), cx));
        Inventory { owner, is_self, store, menu: None, medal, width: Rc::default(), head: None, dim: false, _sub: sub }
    }

    pub fn ingest(&mut self, data: Value, cx: &mut Context<Self>) {
        let owner = if self.is_self { "me".to_owned() } else { self.owner.clone() };
        self.store.update(cx, |s, cx| s.ingest(&owner, data, cx));
    }

    fn tile(&self, b: Badge, shown: bool, interactive: bool, cx: &mut Context<Self>) -> AnyElement {
        let q = art::glow(&b.id, b.tier);
        let line = tier_line(&b, cx);
        let rare = b.rare.is_some_and(|r| r <= 5.0);
        let aria = tp(if shown { "badges.item.ariaShown" } else { "badges.item.aria" }, &[("name", &b.name), ("tier", &line)]);
        let landed = self.store.read(cx).landing(&b.id).filter(|_| self.is_self && !cx.reduce_motion());
        let (b1, b2, b3, is_self) = (b.clone(), b.clone(), b.clone(), self.is_self);
        let tile = div()
            .id(SharedString::from(format!("tile-{}", b.id)))
            .group("tile")
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .gap(p(2.0))
            .min_w_0()
            .px(p(6.0))
            .pt(p(8.0))
            .pb(p(11.0))
            .overflow_hidden()
            .rounded(p(2.0))
            .border_1()
            .border_color(if shown { q.opacity(0.9) } else { rgb(0x2c3036).into() })
            .bg(linear_gradient(180.0, linear_color_stop(rgb(0x2a2e35), 0.0), linear_color_stop(rgb(0x1b1e23), 1.0)))
            .hover(move |s| s.border_color(q.opacity(0.85)).bg(linear_gradient(180.0, linear_color_stop(rgb(0x343943), 0.0), linear_color_stop(rgb(0x1f2228), 1.0))))
            .child(div().absolute().inset_0().bg(linear_gradient(180.0, linear_color_stop(q.opacity(0.16), 0.0), linear_color_stop(q.opacity(0.0), 0.7))))
            .when(shown, |d| d.child(div().absolute().inset_0().border_1().border_color(q.opacity(0.5))))
            .child(div().h(p(70.0)).flex().items_center().justify_center().child(art::view(&b.id, b.tier, 68.0 / 12.5, cx)))
            .child(div().w_full().text_color(rgb(BODY)).font_family(common::sans()).font_weight(FontWeight::SEMIBOLD).text_size(p(13.0)).text_center().line_height(relative(1.23)).child(b.name.clone()))
            .child(div().w_full().text_color(art::bright(q)).font_family(common::sans()).font_weight(FontWeight::SEMIBOLD).text_size(p(12.0)).text_center().line_height(relative(1.33)).child(line))
            .when(shown, |d| d.child(div().absolute().top(p(5.0)).right(p(7.0)).text_color(rgb(0xffd23f)).child("★")))
            .when(rare, |d| d.child(div().absolute().top(p(6.0)).left(p(6.0)).px(p(4.0)).bg(q.opacity(0.3)).text_color(white()).text_size(p(9.0)).font_weight(FontWeight::EXTRA_BOLD).child(t("badges.rareTag"))))
            .child(div().absolute().left_0().right_0().bottom_0().h(px(3.0)).bg(q))
            .tooltip(hover(move |cx| {
                let shown = is_self && store(cx).read(cx).shown().as_deref() == Some(&b3.id);
                card_for(&b3, is_self, interactive.then(|| t(if shown { "badges.tip.stop" } else { "badges.tip.display" })), false, cx)
            }))
            .when(interactive, |d| {
                d.role(Role::Button)
                    .aria_label(aria)
                    .tab_index(0)
                    .focus_visible(|s| s.border_color(c("accent")))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                        let item = display_item(&b1, cx);
                        open_menu(|i: &mut Inventory| &mut i.menu, this, item, ev.position() + point(px(0.0), px(4.0)), window, cx);
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                            let item = display_item(&b2, cx);
                            open_menu(|i: &mut Inventory| &mut i.menu, this, item, ev.position, window, cx);
                        }),
                    )
            });
        match landed {
            // The one just put on display lights up as it lands in its slot.
            Some(at) => tile
                .with_animation(ElementId::Name(format!("just-{at:?}").into()), Animation::new(Duration::from_secs_f32(LAND)), move |d, k| {
                    let left = if k * LAND < LAND_HIT { 0.0 } else { 1.0 - (k * LAND - LAND_HIT) / (LAND - LAND_HIT) };
                    d.child(div().absolute().inset_0().border_2().border_color(q.opacity(0.9 * left)).bg(q.opacity(0.4 * left)))
                })
                .into_any_element(),
            None => tile.into_any_element(),
        }
    }

    fn guest(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(p(10.0))
            .px(p(12.0))
            .py(p(10.0))
            .mb(p(14.0))
            .rounded(p(8.0))
            .border_1()
            .border_dashed()
            .border_color(ca("accent", 0.45))
            .text_color(c("txt2"))
            .font_family(common::sans())
            .child(div().min_w_0().child(common::rich(&t("badges.guest"), FontWeight::BOLD)))
            .child(orbiterm_ui::controls::button("bdg-signin", t("badges.signIn"), orbiterm_ui::controls::Look::Main).on_click(cx.listener(|_, _, _, cx| cx.emit(InventoryEvent::SignIn))))
    }
}

impl Render for Inventory {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (wide, is_self) = (self.width.get(), self.is_self);
        let all = self.store.read(cx);
        let mine = all.mine();
        let data = if is_self { mine } else { all.others.get(&self.owner).map(|(_, v)| v) };
        let note = |text: String| div().py(p(8.0)).text_color(c("txt3")).font_family(common::sans()).child(text);
        let root = div().relative().flex().flex_col().min_w_0().child(common::measure(&self.width));
        let Some(data) = data else { return root.child(note(t("badges.loading"))) };
        if data.get("error").is_some() {
            return root.child(note(t("badges.unavailable")));
        }
        let signed_in = data.get("signedIn").and_then(Value::as_bool) != Some(false);
        let shown = if is_self { all.shown() } else { opt(data, "featured") };
        let raw: Vec<(Value, Option<Value>)> = list(data, "badges")
            .iter()
            .filter(|b| int(b, "tier") > 0)
            .map(|b| (b.clone(), mine.and_then(|m| list(m, "badges").iter().find(|x| js(x, "id") == js(b, "id"))).cloned()))
            .collect();
        let up_next = if is_self { crate::stats::up_next(mine.cloned().as_ref(), wide, cx) } else { None };
        let mut badges: Vec<Badge> = raw.iter().map(|(b, general)| read(b, general.as_ref(), cx)).collect();
        badges.sort_by(|a, b| a.rare.unwrap_or(100.0).total_cmp(&b.rare.unwrap_or(100.0)));
        let n = badges.len();
        let hint = (n > 0 && signed_in).then(|| t(if is_self { "badges.hintMine" } else { "badges.hintTheirs" }));
        let head = self.head.clone().and_then(|h| h(wide, window, cx));
        let bar = div()
            .flex()
            .items_center()
            .gap(p(12.0))
            .mb(p(14.0))
            .child(div().flex_none().text_color(c("accent")).font_family(orbiterm_ui::mono()).font_weight(FontWeight::BOLD).text_size(p(11.0)).child(tp("badges.title", &[("n", &n.to_string())])))
            .child(div().flex_1().min_w_0().text_color(c("txt3")).font_family(common::sans()).text_size(p(13.0)).children(hint))
            .children(head);
        let guest = (is_self && !signed_in).then(|| self.guest(cx));
        // As many columns as fit, each at least 124 wide.
        let columns = ((wide + 8.0) / 132.0).floor().max(1.0) as u16;
        let tiles: Vec<AnyElement> = badges.into_iter().map(|b| (shown.as_deref() == Some(&b.id), b)).map(|(shown, b)| self.tile(b, shown, is_self && signed_in, cx)).collect();
        let body = if !tiles.is_empty() {
            Some(div().grid().grid_cols(columns).gap(p(8.0)).children(tiles))
        } else if signed_in {
            Some(note(t(if is_self { "badges.noneYet" } else { "badges.none" })))
        } else {
            None
        };
        root.children(guest)
            .when(is_self, |d| d.child(self.medal.clone()))
            .child(bar)
            .child(div().when(self.dim, |d| d.opacity(0.42)).children(up_next).when(wide > 0.0, |d| d.children(body)))
            .children(self.menu.as_ref().map(|(m, _)| m.clone()))
    }
}

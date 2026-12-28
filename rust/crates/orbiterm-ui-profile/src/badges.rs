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
use std::collections::HashMap;
use std::rc::Rc;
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
}

struct Handle(Entity<Store>);
impl Global for Handle {}

pub fn store(cx: &mut App) -> Entity<Store> {
    if let Some(h) = cx.try_global::<Handle>() {
        return h.0.clone();
    }
    let e = cx.new(|_| Store { mine: None, mine_asked: false, others: HashMap::new(), asked: HashMap::new(), preview: None, picker: None });
    cx.set_global(Handle(e.clone()));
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

    /// Asks for yours again.
    pub fn load_mine(&mut self, cx: &mut Context<Self>) {
        self.mine_asked = true;
        let task = online::ask(cx, orbiterm_cloud::badges::mine);
        cx.spawn(async move |this, cx| {
            if let Ok(v) = task.await {
                let _ = this.update(cx, |s, cx| {
                    s.mine = Some(v);
                    cx.notify();
                });
            }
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

    fn prestige(&mut self, cx: &mut Context<Self>) {
        let task = online::ask(cx, orbiterm_cloud::badges::prestige);
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |s, cx| match r {
                Ok(v) => {
                    let year = js(&v, "badge");
                    orbiterm_ui::layer::toast(tp("badges.toast.medalDone", &[("year", year.get(8..).unwrap_or("")), ("level", &int(&v, "tier").to_string())]), cx);
                    if let Some(o) = online::Online::global(cx) {
                        o.read(cx).cloud.kick();
                    }
                    s.load_mine(cx);
                }
                Err(e) => orbiterm_ui::layer::toast_error(if e.message() == "not_yet" { t("badges.toast.notYet") } else { t("badges.toast.failedDo") }, cx),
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
    let tiered = g("tiered").and_then(|v| v.as_bool()).unwrap_or_else(|| tiers > 1 || art::is_tiered(&id, None, cx));
    Badge {
        name: art::name(&id, &js(b, "name"), cx),
        how: g("how").and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default(),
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
    let key = format!("badges.unit.{}", if hours { "h" } else { &unit });
    let unit_text = if unit.is_empty() {
        String::new()
    } else if t(&key) != key {
        t(&key)
    } else {
        unit.clone()
    };
    format!("{} / {}{}", v.min(nx) as i64, nx as i64, if unit_text.is_empty() { String::new() } else { format!(" {unit_text}") })
}

fn long_date(iso: &str) -> String {
    common::date_of(iso)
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
    id: String,
}

impl Render for Card {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let grey = |s: String| div().text_color(rgb(MUTED)).text_size(p(12.0)).child(s);
        let head = match &self.big {
            Some((id, tier)) => div()
                .flex()
                .items_center()
                .gap(p(12.0))
                .child(art::view(id, *tier, 6.0, cx))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(p(4.0))
                        .min_w_0()
                        .child(div().text_color(self.q).font_weight(FontWeight::BOLD).text_size(p(18.0)).child(self.name.clone()))
                        .child(grey(self.tier.clone())),
                )
                .into_any_element(),
            None => div()
                .flex()
                .flex_col()
                .gap(p(2.0))
                .child(div().text_color(self.q).font_weight(FontWeight::BOLD).text_size(p(16.0)).child(self.name.clone()))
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
            .child(div().border_t_0().child(head))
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
    let how = if b.how.is_empty() { String::new() } else { art::how(&b.id, &b.how) };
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
        how,
        progress,
        top: mine && b.tiered && b.top && !b.id.starts_with("service-"),
        rare: rare_line(b),
        earned: b.earned_at.as_deref().map(|d| tp("badges.earnedOn", &[("date", &long_date(d))])),
        hint: own_hint,
        id: b.id.clone(),
    }
}

// ---------- a small badge beside a name ----------

/// A displayed badge beside a name (`size` em wide), its card on hover. `owner`: whose it is (an account id), none for yours.
pub fn mini(id: &str, tier: i64, size: f32, owner: Option<&str>, cx: &mut App) -> Stateful<Div> {
    let (bid, owner) = (id.to_owned(), owner.map(str::to_owned));
    let label = format!("{}{}", art::name(id, "", cx), { let tn = art::tier_name(id, tier, None, cx); if tn.is_empty() { String::new() } else { format!(" · {tn}") } });
    div().id(SharedString::from(format!("mini-{id}-{tier}"))).flex().flex_none().items_center().aria_label(label).child(art::view(id, tier, size, cx)).tooltip(move |_, cx| {
        let st = store(cx);
        let mine = owner.is_none();
        let data = if mine { st.read(cx).mine.clone() } else { st.read(cx).others.get(owner.as_deref().unwrap_or("")).map(|(_, v)| v.clone()) };
        if let Some(o) = owner.as_deref() {
            st.update(cx, |s, cx| s.load_of(o, cx));
        }
        let found = data.as_ref().and_then(|d| list(d, "badges").iter().find(|x| js(x, "id") == bid).cloned());
        let general = st.read(cx).mine.clone().and_then(|m| list(&m, "badges").iter().find(|x| js(x, "id") == bid).cloned());
        let base = found.clone().or_else(|| general.clone()).unwrap_or_else(|| json!({ "id": bid }));
        let mut badge = read(&base, general.as_ref(), cx);
        badge.tier = tier;
        if found.is_none() {
            badge.earned_at = None;
        }
        let card = card_for(&badge, mine, None, true, cx);
        cx.new(|_| card).into()
    })
}

// ---------- the badge displayed (the profile's hero) ----------

pub struct Showcase {
    owner: String,
    is_self: bool,
    store: Entity<Store>,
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
                if !s.mine_asked {
                    s.load_mine(cx);
                }
            } else {
                s.load_of(&owner, cx);
            }
        });
        Showcase { owner, is_self, store, _sub: sub }
    }

    /// The profile screen's answer for `badges`.
    pub fn ingest(&mut self, data: Value, cx: &mut Context<Self>) {
        let owner = if self.is_self { "me".to_owned() } else { self.owner.clone() };
        self.store.update(cx, |s, cx| s.ingest(&owner, data, cx));
    }
}

impl Render for Showcase {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let st = self.store.read(cx);
        let (data, shown) = if self.is_self { (st.mine.clone(), st.shown()) } else { let d = st.others.get(&self.owner).map(|(_, v)| v.clone()); let f = d.as_ref().and_then(|d| opt(d, "featured")); (d, f) };
        let general = st.mine.clone();
        let badge = shown.and_then(|id| data.as_ref().and_then(|d| list(d, "badges").iter().find(|x| js(x, "id") == id && int(x, "tier") > 0).cloned()));
        let signed_in = data.as_ref().is_none_or(|d| d.get("signedIn").and_then(Value::as_bool).unwrap_or(true));
        match badge {
            Some(raw) => {
                let b = read(&raw, general.as_ref().and_then(|m| list(m, "badges").iter().find(|x| js(x, "id") == js(&raw, "id"))), cx);
                let q = art::glow(&b.id, b.tier);
                let tip = if self.is_self { t("badges.slot.mine") } else { t("badges.slot.theirs") };
                let line = tier_line(&b, cx);
                let card = card_for(&b, self.is_self, None, true, cx);
                div()
                    .id("show-slot")
                    .flex()
                    .items_center()
                    .gap(p(16.0))
                    .px(p(16.0))
                    .py(p(14.0))
                    .rounded(p(4.0))
                    .border_1()
                    .border_color(q.opacity(0.7))
                    .bg(q.opacity(0.14))
                    .aria_label(format!("{}: {}, {}", t("badges.displayed"), b.name, line))
                    .child(div().size(p(56.0)).flex_none().child(art::view(&b.id, b.tier, 56.0 / 12.5, cx)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .gap(p(2.0))
                            .child(div().text_color(rgb(MUTED)).text_size(p(10.0)).font_weight(FontWeight::BOLD).child(t("badges.displayed")))
                            .child(orbiterm_ui::one_line(b.name.clone()).text_color(white()).font_weight(FontWeight::SEMIBOLD).text_size(p(15.0)))
                            .child(div().text_color(q).font_weight(FontWeight::BOLD).text_size(p(13.0)).child(line)),
                    )
                    .tooltip(move |_, cx| {
                        let card = card.clone();
                        let _ = &tip;
                        cx.new(|_| card).into()
                    })
                    .into_any_element()
            }
            None => {
                if !self.is_self {
                    return div().into_any_element();
                }
                let text = if data.is_some() && !signed_in { t("badges.slot.signIn") } else { t("badges.slot.empty") };
                div()
                    .flex()
                    .items_center()
                    .gap(p(16.0))
                    .px(p(16.0))
                    .py(p(14.0))
                    .rounded(p(4.0))
                    .border_1()
                    .border_color(white().opacity(0.18))
                    .bg(black().opacity(0.3))
                    .min_w_0()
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
                            .child(div().text_size(p(13.0)).child(text)),
                    )
                    .into_any_element()
            }
        }
    }
}

// ---------- the inventory ----------

/// What the inventory asks of the window around it.
pub enum InventoryEvent {
    /// "sign in" on a guest's page.
    SignIn,
}

pub struct Inventory {
    owner: String,
    is_self: bool,
    store: Entity<Store>,
    menu: Option<(Entity<menu::Menu>, Subscription)>,
    asking: bool,
    _sub: Subscription,
}

impl EventEmitter<InventoryEvent> for Inventory {}

impl Inventory {
    pub fn new(owner: &str, is_self: bool, cx: &mut Context<Self>) -> Self {
        let is_self = is_self || owner == "me";
        let store = store(cx);
        let sub = cx.observe(&store, |_, _, cx| cx.notify());
        let owner = owner.to_owned();
        store.update(cx, |s, cx| {
            if is_self {
                if !s.mine_asked {
                    s.load_mine(cx);
                }
            } else {
                s.load_of(&owner, cx);
            }
        });
        Inventory { owner, is_self, store, menu: None, asking: false, _sub: sub }
    }

    pub fn ingest(&mut self, data: Value, cx: &mut Context<Self>) {
        let owner = if self.is_self { "me".to_owned() } else { self.owner.clone() };
        self.store.update(cx, |s, cx| s.ingest(&owner, data, cx));
    }

    fn open_menu(&mut self, b: Badge, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.store.read(cx).shown();
        let picker = self.store.read(cx).picker.clone();
        let store = self.store.clone();
        let item = if b.tier == 0 {
            menu::Item::Off(tp("badges.menu.locked", &[("how", &art::how(&b.id, &b.how))]).into())
        } else {
            let (id, off) = (b.id.clone(), shown.as_deref() == Some(&b.id));
            let pick = if off { None } else { Some(id) };
            menu::Item::new(t(if off { "badges.menu.off" } else { "badges.menu.on" }), move |window, cx| match &picker {
                Some(f) => f(pick.clone(), window, cx),
                None => store.update(cx, |s, cx| s.feature(pick.clone(), false, cx)),
            })
        };
        let m = menu::Menu::open(vec![item], at, window, cx);
        let sub = cx.subscribe(&m, |this, _, _: &DismissEvent, cx| {
            this.menu = None;
            cx.notify();
        });
        self.menu = Some((m, sub));
        cx.notify();
    }

    fn banner(&self, mine: &Value, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !mine.get("prestige").is_some_and(|p| jb(p, "can")) {
            return None;
        }
        use chrono::Datelike;
        let year = chrono::Local::now().year();
        let id = format!("service-{year}");
        let have = list(mine, "badges").iter().find(|b| js(b, "id") == id).map_or(0, |b| int(b, "tier"));
        if have >= 6 {
            return None;
        }
        let next = have + 1;
        let q = art::glow(&id, next);
        let pips = (0..6).map(|i| {
            let color = art::glow(&id, i + 1);
            div().size(p(10.0)).rounded_full().border_1().border_color(color).when(i < have, |d| d.bg(color)).when(i == have, |d| d.bg(color.opacity(0.3)))
        });
        let asking = self.asking;
        let this = cx.weak_entity();
        let (a, b2, c2) = (this.clone(), this.clone(), this.clone());
        let store = self.store.clone();
        let action = if asking {
            div()
                .flex()
                .items_center()
                .gap(p(10.0))
                .child(div().text_color(rgb(BODY)).child(t("badges.medal.ask")))
                .child(
                    orbiterm_ui::controls::button("sm-yes", t("badges.medal.yes"), orbiterm_ui::controls::Look::Main).on_click(move |_, _, cx| {
                        let _ = a.update(cx, |t, cx| {
                            t.asking = false;
                            cx.notify();
                        });
                        store.update(cx, |s, cx| s.prestige(cx));
                    }),
                )
                .child(orbiterm_ui::controls::button("sm-no", t("badges.medal.cancel"), orbiterm_ui::controls::Look::Quiet).on_click(move |_, _, cx| {
                    let _ = b2.update(cx, |t, cx| {
                        t.asking = false;
                        cx.notify();
                    });
                }))
        } else {
            div().child(orbiterm_ui::controls::button("sm-get", t("badges.medal.get"), orbiterm_ui::controls::Look::Main).on_click(move |_, _, cx| {
                let _ = c2.update(cx, |t, cx| {
                    t.asking = true;
                    cx.notify();
                });
            }))
        };
        Some(
            div()
                .flex()
                .items_center()
                .gap(p(18.0))
                .p(p(14.0))
                .mb(p(14.0))
                .rounded(p(6.0))
                .border_1()
                .border_color(q.opacity(0.7))
                .bg(q.opacity(0.12))
                .child(div().flex_none().child(art::art_view(&id, next, 132.0 / 12.5, true, cx)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(p(5.0))
                        .child(div().text_color(rgb(0xffd23f)).text_size(p(10.0)).font_weight(FontWeight::BOLD).child(t("badges.medal.level60")))
                        .child(div().text_color(white()).text_size(p(18.0)).font_weight(FontWeight::BOLD).child(tp("badges.medal.title", &[("year", &year.to_string())])))
                        .child(div().text_color(rgb(BODY)).child(if have > 0 { tp("badges.medal.textNext", &[("level", &next.to_string())]) } else { t("badges.medal.textFirst") }))
                        .child(div().flex().items_center().gap(p(6.0)).children(pips).child(div().ml(p(6.0)).text_color(rgb(MUTED)).text_size(p(12.0)).child(tp("badges.medal.pips", &[("have", &have.to_string())])))),
                )
                .child(div().flex_none().child(action))
                .into_any_element(),
        )
    }

    fn tile(&self, b: Badge, shown: bool, interactive: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let q = if b.tier > 0 { art::glow(&b.id, b.tier) } else { art::grey() };
        let line = tier_line(&b, cx);
        let rare = b.tier > 0 && b.rare.is_some_and(|r| r <= 5.0);
        let card = card_for(&b, interactive, interactive.then(|| t(if shown { "badges.tip.stop" } else { "badges.tip.display" })), false, cx);
        let aria = tp(if shown { "badges.item.ariaShown" } else { "badges.item.aria" }, &[("name", &b.name), ("tier", &line)]);
        let (b1, b2) = (b.clone(), b.clone());
        div()
            .id(SharedString::from(format!("tile-{}", b.id)))
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .gap(p(2.0))
            .w(p(124.0))
            .px(p(6.0))
            .pt(p(8.0))
            .pb(p(11.0))
            .overflow_hidden()
            .rounded(p(2.0))
            .border_1()
            .border_color(if shown { q.opacity(0.9) } else { rgb(0x2c3036).into() })
            .bg(linear_gradient(180.0, linear_color_stop(rgb(0x2a2e35), 0.0), linear_color_stop(rgb(0x1b1e23), 1.0)))
            .when(interactive, |d| d.cursor_pointer().hover(move |s| s.border_color(q.opacity(0.85))))
            .aria_label(aria)
            .child(div().absolute().inset_0().bg(q.opacity(0.08)))
            .child(div().h(p(70.0)).flex().items_center().justify_center().child(art::view(&b.id, b.tier, 68.0 / 12.5, cx)))
            .child(div().text_color(rgb(BODY)).font_weight(FontWeight::SEMIBOLD).text_size(p(13.0)).text_center().line_height(relative(1.2)).child(b.name.clone()))
            .child(div().text_color(q).font_weight(FontWeight::SEMIBOLD).text_size(p(12.0)).child(line))
            .when(shown, |d| d.child(div().absolute().top(p(5.0)).right(p(7.0)).text_color(rgb(0xffd23f)).child("★")))
            .when(rare, |d| d.child(div().absolute().top(p(6.0)).left(p(6.0)).px(p(4.0)).bg(q.opacity(0.3)).text_color(white()).text_size(p(9.0)).font_weight(FontWeight::EXTRA_BOLD).child(t("badges.rareTag"))))
            .child(div().absolute().left_0().right_0().bottom_0().h(px(3.0)).bg(q))
            .tooltip(move |_, cx| {
                let card = card.clone();
                cx.new(|_| card).into()
            })
            .when(interactive, |d| {
                d.on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                    let at = match ev {
                        ClickEvent::Mouse(m) => m.up.position,
                        _ => window.mouse_position(),
                    };
                    this.open_menu(b1.clone(), at, window, cx);
                }))
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| this.open_menu(b2.clone(), ev.position, window, cx)))
            })
    }
}

impl Render for Inventory {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let st = self.store.read(cx);
        let shown_mine = st.shown();
        let data = if self.is_self { st.mine.clone() } else { st.others.get(&self.owner).map(|(_, v)| v.clone()) };
        let general = st.mine.clone();
        let root = div().flex().flex_col().min_w_0();
        let Some(data) = data else {
            return root.child(orbiterm_ui::controls::empty(orbiterm_ui::icons::TROPHY, t("badges.loading"), String::new())).into_any_element();
        };
        if data.get("error").is_some() {
            return root.child(div().p(em(1.0)).text_color(c("dim")).child(t("badges.unavailable"))).into_any_element();
        }
        let mut badges: Vec<Badge> = list(&data, "badges")
            .iter()
            .filter(|b| int(b, "tier") > 0)
            .map(|b| {
                let g = general.as_ref().and_then(|m| list(m, "badges").iter().find(|x| js(x, "id") == js(b, "id"))).cloned();
                read(b, g.as_ref(), cx)
            })
            .collect();
        badges.sort_by(|a, b| a.rare.unwrap_or(100.0).partial_cmp(&b.rare.unwrap_or(100.0)).unwrap_or(std::cmp::Ordering::Equal));
        let signed_in = data.get("signedIn").and_then(Value::as_bool).unwrap_or(true);
        let featured_theirs = opt(&data, "featured");
        let guest = (self.is_self && !signed_in).then(|| {
            let html = t("badges.guest");
            let (bold, rest) = match (html.find("<b>"), html.find("</b>")) {
                (Some(a), Some(b)) => (html[a + 3..b].to_owned(), html[b + 4..].replace("<b>", "").replace("</b>", "")),
                _ => (String::new(), html.clone()),
            };
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(p(10.0))
                .px(p(12.0))
                .py(p(10.0))
                .mb(p(10.0))
                .rounded(p(8.0))
                .border_1()
                .border_color(ca("accent", 0.45))
                .text_color(c("txt2"))
                .child(div().child(div().child(format!("{bold}{rest}"))))
                .child(orbiterm_ui::controls::button("bdg-signin", t("badges.signIn"), orbiterm_ui::controls::Look::Plain).on_click(cx.listener(|_, _, _, cx| cx.emit(InventoryEvent::SignIn))))
        });
        let banner = if self.is_self { self.banner(&data, cx) } else { None };
        let n = badges.len();
        let hint = if n > 0 && (!self.is_self || signed_in) { Some(t(if self.is_self { "badges.hintMine" } else { "badges.hintTheirs" })) } else { None };
        let bar = div()
            .flex()
            .items_baseline()
            .gap(p(12.0))
            .mb(p(14.0))
            .child(div().text_color(c("accent")).font_weight(FontWeight::BOLD).text_size(p(11.0)).child(tp("badges.title", &[("n", &n.to_string())])))
            .when_some(hint, |d, h| d.child(div().text_color(c("txt3")).text_size(p(13.0)).child(h)));
        let is_self = self.is_self;
        let tiles: Vec<AnyElement> = badges
            .into_iter()
            .map(|b| {
                let shown = if is_self { shown_mine.as_deref() == Some(&b.id) } else { featured_theirs.as_deref() == Some(&b.id) };
                self.tile(b, shown, is_self && signed_in, cx).into_any_element()
            })
            .collect();
        let body = if tiles.is_empty() {
            if self.is_self && !signed_in { div() } else { div().p(em(1.0)).text_color(c("dim")).child(t(if self.is_self { "badges.noneYet" } else { "badges.none" })) }
        } else {
            div().flex().flex_wrap().gap(p(8.0)).children(tiles)
        };
        root.children(guest).children(banner).child(bar).child(body).children(self.menu.as_ref().map(|(m, _)| m.clone())).into_any_element()
    }
}

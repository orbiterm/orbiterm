//! A badge's card: what it says, the hover and the mini coin.
use super::*;

/// A badge as the lists show it, the general facts of `mine` filled in.
#[derive(Clone)]
pub(super) struct Badge {
    pub(super) id: String,
    pub(super) tier: i64,
    pub(super) name: String,
    pub(super) how: String,
    pub(super) rare: Option<f64>,
    pub(super) tiered: bool,
    pub(super) top: bool,
    pub(super) earned_at: Option<String>,
    pub(super) progress: Option<Value>,
}

pub(super) fn read(b: &Value, general: Option<&Value>, cx: &mut App) -> Badge {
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

pub(super) fn tier_line(b: &Badge, cx: &mut App) -> String {
    let line = art::tier_name(&b.id, b.tier, Some(b.tiered), cx);
    if line.is_empty() { t("badges.earned") } else { line }
}

pub(super) fn number(v: f64) -> String {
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

#[derive(Clone)]
pub(super) struct Card {
    pub(super) q: Hsla,
    /// The big badge (hover card of a small one) or the plain card of the inventory.
    pub(super) big: Option<(String, i64)>,
    pub(super) name: String,
    pub(super) tier: String,
    pub(super) how: String,
    pub(super) progress: Option<(String, f32, String)>,
    pub(super) top: bool,
    pub(super) rare: Option<(String, bool)>,
    pub(super) earned: Option<String>,
    pub(super) hint: Option<String>,
}

/// The card, written again when more is known of the badge.
pub(super) struct Hover {
    pub(super) make: Box<dyn Fn(&mut App) -> Card>,
    pub(super) card: Card,
    pub(super) _sub: Subscription,
}

/// A tooltip that shows the card `make` writes.
pub(super) fn hover(make: impl Fn(&mut App) -> Card + Clone + 'static) -> impl Fn(&mut Window, &mut App) -> AnyView {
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

pub(super) fn rare_line(b: &Badge) -> Option<(String, bool)> {
    let r = b.rare?;
    let hot = r <= 5.0;
    let text = tp(if b.tiered { "badges.rarity.tier" } else { "badges.rarity.badge" }, &[("pct", &number(r))]);
    Some((if hot { format!("{}{text}", t("badges.rarePrefix")) } else { text }, hot))
}

pub(super) fn card_for(b: &Badge, mine: bool, own_hint: Option<String>, big: bool, cx: &mut App) -> Card {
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

impl Card {
    pub(super) fn draw(&self, cx: &mut App) -> Div {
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
